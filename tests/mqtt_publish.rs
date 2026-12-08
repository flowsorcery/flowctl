use base64::Engine;
use flowctl::commands::deploy::publish_ota_to_broker;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

#[derive(Debug, Clone, PartialEq, Eq)]
struct PublishedMessage {
    topic: String,
    retain: bool,
    qos: u8,
    payload: Vec<u8>,
}

async fn run_mock_mqtt_server(listener: TcpListener, tx: mpsc::UnboundedSender<PublishedMessage>) {
    let (mut stream, _) = listener.accept().await.expect("accept connection");

    // 1. Read CONNECT packet
    let mut header = [0u8; 2];
    stream
        .read_exact(&mut header)
        .await
        .expect("read connect header");
    assert_eq!(header[0] & 0xF0, 0x10, "Expected CONNECT packet");
    let mut remaining = vec![0u8; header[1] as usize];
    stream
        .read_exact(&mut remaining)
        .await
        .expect("read connect body");

    // Send CONNACK: 0x20, length 2, session_present 0, return_code 0 (accepted)
    stream
        .write_all(&[0x20, 0x02, 0x00, 0x00])
        .await
        .expect("send connack");

    // 2. Read packets until disconnect
    loop {
        let mut byte1 = [0u8; 1];
        if stream.read_exact(&mut byte1).await.is_err() {
            break;
        }
        let packet_type = (byte1[0] & 0xF0) >> 4;
        let flags = byte1[0] & 0x0F;

        if packet_type == 14 {
            // DISCONNECT (0xE0)
            break;
        }

        if packet_type == 3 {
            // PUBLISH
            let qos = (flags >> 1) & 0x03;
            let retain = (flags & 0x01) != 0;

            // Read remaining length (simplified for lengths < 128 or multi-byte)
            let mut rem_len: usize = 0;
            let mut multiplier: usize = 1;
            loop {
                let mut b = [0u8; 1];
                stream.read_exact(&mut b).await.expect("read rem len");
                rem_len += ((b[0] & 0x7F) as usize) * multiplier;
                if (b[0] & 0x80) == 0 {
                    break;
                }
                multiplier *= 128;
            }

            let mut body = vec![0u8; rem_len];
            stream
                .read_exact(&mut body)
                .await
                .expect("read publish body");

            let topic_len = u16::from_be_bytes([body[0], body[1]]) as usize;
            let topic = String::from_utf8(body[2..2 + topic_len].to_vec()).expect("utf8 topic");
            let mut offset = 2 + topic_len;

            let mut packet_id = 0u16;
            if qos > 0 {
                packet_id = u16::from_be_bytes([body[offset], body[offset + 1]]);
                offset += 2;
            }

            let payload = body[offset..].to_vec();

            tx.send(PublishedMessage {
                topic,
                retain,
                qos,
                payload,
            })
            .unwrap();

            if qos == 1 {
                // Send PUBACK
                let puback = [0x40, 0x02, (packet_id >> 8) as u8, (packet_id & 0xFF) as u8];
                stream.write_all(&puback).await.expect("send puback");
            }
        }
    }
}

#[tokio::test]
async fn test_mqtt_publish_order_chunks_strictly_before_manifest() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, mut rx) = mpsc::unbounded_channel();

    tokio::spawn(run_mock_mqtt_server(listener, tx));

    let topic_prefix = "fls/wh-north/edge/dev-42";
    let chunk0 = b"ELK1chunk0data";
    let chunk1 = b"ELK1chunk1data";
    let chunks_b64 = vec![
        base64::prelude::BASE64_STANDARD.encode(chunk0),
        base64::prelude::BASE64_STANDARD.encode(chunk1),
    ];
    let manifest_json = r#"{"v":1,"rev":"rev-42","revn":42,"size":100}"#;

    let broker_url = format!("mqtt://127.0.0.1:{port}");
    publish_ota_to_broker(&broker_url, topic_prefix, &chunks_b64, manifest_json)
        .await
        .expect("publish successfully");

    let mut received = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        received.push(msg);
    }

    assert_eq!(received.len(), 3, "Expected 2 chunks + 1 manifest");

    // Message 0: chunk 0
    assert_eq!(received[0].topic, "fls/wh-north/edge/dev-42/chunk/0");
    assert_eq!(received[0].qos, 1);
    assert!(received[0].retain, "Chunk 0 must have retain = true");
    assert_eq!(received[0].payload, chunk0);

    // Message 1: chunk 1
    assert_eq!(received[1].topic, "fls/wh-north/edge/dev-42/chunk/1");
    assert_eq!(received[1].qos, 1);
    assert!(received[1].retain, "Chunk 1 must have retain = true");
    assert_eq!(received[1].payload, chunk1);

    // Message 2: manifest
    assert_eq!(received[2].topic, "fls/wh-north/edge/dev-42/manifest");
    assert_eq!(received[2].qos, 1);
    assert!(received[2].retain, "Manifest must have retain = true");
    assert_eq!(received[2].payload, manifest_json.as_bytes());
}
