use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum DeployError {
    #[error("Chart spec error: {0}")]
    InvalidChartSpec(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Client error: {0}")]
    Client(#[from] crate::client::ClientError),
    #[error("Checksum mismatch: expected {expected}, actual {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("MQTT error: {0}")]
    Mqtt(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartSpecArg {
    pub name: String,
    pub smc_path: PathBuf,
}

pub fn parse_chart_spec(s: &str) -> Result<ChartSpecArg, DeployError> {
    let s = s.trim();
    let (name, rest) = s
        .split_once('=')
        .ok_or_else(|| DeployError::InvalidChartSpec(format!("missing '=' in chart spec '{s}'")))?;

    let name = name.trim();
    if name.is_empty() {
        return Err(DeployError::InvalidChartSpec(
            "empty chart name".to_string(),
        ));
    }

    let rest = rest.trim();
    if rest.is_empty() {
        return Err(DeployError::InvalidChartSpec(format!(
            "missing path in chart spec '{s}'"
        )));
    }

    Ok(ChartSpecArg {
        name: name.to_string(),
        smc_path: PathBuf::from(rest),
    })
}

pub fn parse_charts(specs: &[String]) -> Result<Vec<ChartSpecArg>, DeployError> {
    if specs.is_empty() {
        return Err(DeployError::InvalidChartSpec(
            "at least 1 chart must be specified".to_string(),
        ));
    }
    if specs.len() > 8 {
        return Err(DeployError::InvalidChartSpec(format!(
            "too many charts ({}): maximum is 8",
            specs.len()
        )));
    }

    let mut parsed = Vec::with_capacity(specs.len());
    let mut names = HashSet::new();

    for spec_str in specs {
        let chart = parse_chart_spec(spec_str)?;
        if !names.insert(chart.name.clone()) {
            return Err(DeployError::InvalidChartSpec(format!(
                "duplicate chart name '{}'",
                chart.name
            )));
        }
        parsed.push(chart);
    }

    Ok(parsed)
}

pub fn write_deploy_to_dir(
    out_dir: &Path,
    manifest_json: &str,
    package_b64: &str,
    chunks_b64: &[String],
) -> Result<(), DeployError> {
    let package_bytes = base64::prelude::BASE64_STANDARD.decode(package_b64)?;

    // Check sha256 against manifest if present
    let mut hasher = Sha256::new();
    hasher.update(&package_bytes);
    let actual_sha256 = hex::encode(hasher.finalize());

    let val: serde_json::Value = serde_json::from_str(manifest_json)?;
    if let Some(expected_sha256) = val.get("sha256").and_then(|v| v.as_str()) {
        if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
            return Err(DeployError::ChecksumMismatch {
                expected: expected_sha256.to_string(),
                actual: actual_sha256,
            });
        }
    }

    fs::create_dir_all(out_dir)?;

    // Write manifest.json
    let formatted_manifest = serde_json::to_string_pretty(&val)?;
    fs::write(out_dir.join("manifest.json"), formatted_manifest.as_bytes())?;

    // Write package.elpk
    fs::write(out_dir.join("package.elpk"), &package_bytes)?;

    // Write chunk_<seq>.elk1
    for (seq, chunk_b64) in chunks_b64.iter().enumerate() {
        let chunk_bytes = base64::prelude::BASE64_STANDARD.decode(chunk_b64)?;
        let chunk_filename = format!("chunk_{seq}.elk1");
        fs::write(out_dir.join(chunk_filename), &chunk_bytes)?;
    }

    Ok(())
}

fn parse_broker_target(broker_url: &str) -> Result<(String, u16), DeployError> {
    let s = broker_url.trim();
    let s = s.strip_prefix("mqtt://").unwrap_or(s);
    let s = s.strip_prefix("tcp://").unwrap_or(s);

    if let Some((host, port_str)) = s.split_once(':') {
        let port: u16 = port_str
            .parse()
            .map_err(|_| DeployError::Mqtt(format!("invalid broker port in '{broker_url}'")))?;
        Ok((host.to_string(), port))
    } else {
        Ok((s.to_string(), 1883))
    }
}

pub async fn publish_ota_to_broker(
    broker_url: &str,
    topic_prefix: &str,
    chunks_b64: &[String],
    manifest_json: &str,
) -> Result<(), DeployError> {
    let (host, port) = parse_broker_target(broker_url)?;
    let client_id = format!("fls-deploy-{}", std::process::id());

    let mut mqttoptions = rumqttc::MqttOptions::new(client_id, host, port);
    mqttoptions.set_keep_alive(Duration::from_secs(10));
    mqttoptions.set_clean_session(true);

    let (client, mut eventloop) = rumqttc::AsyncClient::new(mqttoptions, 64);

    let total_chunks = chunks_b64.len();
    let topic_prefix = topic_prefix.trim_end_matches('/');

    // Decode chunks upfront to avoid partial publication on bad base64
    let mut decoded_chunks = Vec::with_capacity(total_chunks);
    for chunk_b64 in chunks_b64 {
        let bytes = base64::prelude::BASE64_STANDARD.decode(chunk_b64)?;
        decoded_chunks.push(bytes);
    }

    // Publish all chunks strictly before manifest
    let client_clone = client.clone();
    let topic_pfx = topic_prefix.to_string();
    let manifest_payload = manifest_json.as_bytes().to_vec();

    let publish_task = tokio::spawn(async move {
        // Publish chunks
        for (seq, chunk_bytes) in decoded_chunks.into_iter().enumerate() {
            let topic = format!("{topic_pfx}/chunk/{seq}");
            client_clone
                .publish(topic, rumqttc::QoS::AtLeastOnce, true, chunk_bytes)
                .await
                .map_err(|e| DeployError::Mqtt(e.to_string()))?;
        }

        // Publish manifest
        let manifest_topic = format!("{topic_pfx}/manifest");
        client_clone
            .publish(
                manifest_topic,
                rumqttc::QoS::AtLeastOnce,
                true,
                manifest_payload,
            )
            .await
            .map_err(|e| DeployError::Mqtt(e.to_string()))?;

        Ok::<(), DeployError>(())
    });

    // Total QoS 1 messages published = total_chunks + 1 (manifest)
    let total_expected_pubacks = total_chunks + 1;
    let mut received_pubacks = 0;

    let timeout_duration = Duration::from_secs(15);
    let start = std::time::Instant::now();

    loop {
        if start.elapsed() > timeout_duration {
            return Err(DeployError::Mqtt(
                "timed out waiting for MQTT PUBACKs".to_string(),
            ));
        }

        tokio::select! {
            res = tokio::time::timeout(Duration::from_millis(100), eventloop.poll()) => {
                match res {
                    Ok(Ok(rumqttc::Event::Incoming(rumqttc::Packet::PubAck(_)))) => {
                        received_pubacks += 1;
                        if received_pubacks >= total_expected_pubacks {
                            break;
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => {
                        return Err(DeployError::Mqtt(format!("MQTT eventloop error: {e}")));
                    }
                    Err(_) => {
                        // poll timeout tick, continue checking
                    }
                }
            }
        }
    }

    // Await publish task
    publish_task
        .await
        .map_err(|e| DeployError::Mqtt(format!("publish task join error: {e}")))??;

    // Disconnect cleanly
    let _ = client.disconnect().await;

    Ok(())
}

pub struct DeployArgs<'a> {
    pub device_id: &'a str,
    pub charts: &'a [String],
    pub board: Option<&'a str>,
    pub chunk_size: Option<u32>,
    pub broker: Option<&'a str>,
    pub out: Option<&'a Path>,
}

pub async fn run_deploy(
    client: &crate::client::FlsClient,
    args: DeployArgs<'_>,
) -> Result<(), DeployError> {
    let parsed_specs = parse_charts(args.charts)?;

    let mut chart_specs = Vec::with_capacity(parsed_specs.len());
    for spec in parsed_specs {
        let smc_source = fs::read_to_string(&spec.smc_path)?;
        let caps = extract_caps_from_source(&smc_source);

        chart_specs.push(crate::client::ChartSpec {
            name: spec.name,
            smc_source,
            capabilities: caps,
        });
    }

    let req = crate::client::OtaPackRequest {
        device_id: args.device_id.to_string(),
        board: args.board.map(str::to_string),
        chunk_size: args.chunk_size,
        charts: chart_specs,
    };

    println!(
        "Requesting OTA package compilation for device '{}'...",
        args.device_id
    );
    let resp = client.ota_pack(&req).await?;

    let manifest_json = serde_json::to_string_pretty(&resp.manifest)?;

    // Verify local package checksum
    let package_bytes = base64::prelude::BASE64_STANDARD.decode(&resp.package_b64)?;
    let mut hasher = Sha256::new();
    hasher.update(&package_bytes);
    let actual_sha256 = hex::encode(hasher.finalize());

    if let Some(expected_sha256) = resp.manifest.get("sha256").and_then(|v| v.as_str()) {
        if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
            return Err(DeployError::ChecksumMismatch {
                expected: expected_sha256.to_string(),
                actual: actual_sha256,
            });
        }
    }

    println!(
        "Compiled revision {} (revn {}) — {} bytes across {} chunks",
        resp.rev,
        resp.revn,
        package_bytes.len(),
        resp.chunks_b64.len()
    );

    if let Some(out_dir) = args.out {
        write_deploy_to_dir(out_dir, &manifest_json, &resp.package_b64, &resp.chunks_b64)?;
        println!("Exported OTA update files to {}", out_dir.display());
    }

    if let Some(broker_url) = args.broker {
        println!(
            "Publishing update to broker {} on prefix '{}'...",
            broker_url, resp.topic_prefix
        );
        publish_ota_to_broker(
            broker_url,
            &resp.topic_prefix,
            &resp.chunks_b64,
            &manifest_json,
        )
        .await?;
        println!(
            "Successfully published {} retained chunks and manifest to broker.",
            resp.chunks_b64.len()
        );
    }

    if args.out.is_none() && args.broker.is_none() {
        println!("\nDeployment artifacts ready (no --out or --broker specified):");
        println!("  Topic prefix: {}", resp.topic_prefix);
        println!("  Package SHA:  {}", actual_sha256);
        println!("  Chunks:       {}", resp.chunks_b64.len());
    }

    Ok(())
}

fn extract_caps_from_source(source: &str) -> Vec<String> {
    let mut caps = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# caps:") {
            for part in rest.split(|c: char| c == ',' || c.is_whitespace()) {
                let p = part.trim();
                if !p.is_empty() {
                    caps.push(p.to_string());
                }
            }
        }
    }
    caps
}
