use base64::Engine;
use flowctl::commands::deploy::write_deploy_to_dir;
use sha2::{Digest, Sha256};
use std::fs;

#[test]
fn test_write_deploy_to_dir_success() {
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("dist");

    let package_bytes = b"fake elpk package content with binary \x00\x01\x02";
    let mut hasher = Sha256::new();
    hasher.update(package_bytes);
    let expected_sha256 = hex::encode(hasher.finalize());

    let package_b64 = base64::prelude::BASE64_STANDARD.encode(package_bytes);
    let chunk0_bytes = b"ELK1chunk0data";
    let chunk1_bytes = b"ELK1chunk1data";
    let chunks_b64 = vec![
        base64::prelude::BASE64_STANDARD.encode(chunk0_bytes),
        base64::prelude::BASE64_STANDARD.encode(chunk1_bytes),
    ];

    let manifest_json = format!(
        r#"{{"v":1,"rev":"rev-test-1","revn":1,"sha256":"{}","size":{}}}"#,
        expected_sha256,
        package_bytes.len()
    );

    write_deploy_to_dir(&out_dir, &manifest_json, &package_b64, &chunks_b64)
        .expect("write deploy to dir");

    assert!(out_dir.join("manifest.json").exists());
    assert!(out_dir.join("package.elpk").exists());
    assert!(out_dir.join("chunk_0.elk1").exists());
    assert!(out_dir.join("chunk_1.elk1").exists());

    let written_package = fs::read(out_dir.join("package.elpk")).unwrap();
    assert_eq!(written_package, package_bytes);

    let written_chunk0 = fs::read(out_dir.join("chunk_0.elk1")).unwrap();
    assert_eq!(written_chunk0, chunk0_bytes);

    let written_chunk1 = fs::read(out_dir.join("chunk_1.elk1")).unwrap();
    assert_eq!(written_chunk1, chunk1_bytes);
}

#[test]
fn test_write_deploy_to_dir_checksum_mismatch() {
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("dist_bad");

    let package_bytes = b"valid package";
    let package_b64 = base64::prelude::BASE64_STANDARD.encode(package_bytes);
    let bad_sha256 = "0000000000000000000000000000000000000000000000000000000000000000";

    let manifest_json =
        format!(r#"{{"v":1,"rev":"rev-bad","revn":1,"sha256":"{bad_sha256}","size":13}}"#);

    let res = write_deploy_to_dir(&out_dir, &manifest_json, &package_b64, &[]);
    assert!(res.is_err(), "Must reject sha256 mismatch");
}
