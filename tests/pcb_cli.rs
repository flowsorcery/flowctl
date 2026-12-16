use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

fn flowctl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_flowctl")
}

fn sample_r1_profile_json(locked: bool) -> Value {
    json!({
        "schema_version": 1,
        "board_slug": "esp32s3-devkit-template",
        "revision": "r1",
        "parent_revision": null,
        "display_name": "ESP32-S3 Starter Extended Template",
        "locked": locked,
        "mcu_family": "esp32s3",
        "core_template": "esp32s3-wroom1-usbc-v1",
        "form_factor": "compact-50x40",
        "parts": [
            {
                "logical_part_id": "led1",
                "designator": "LED1",
                "kind": "led",
                "tier": "Tier1",
                "lcsc_id": "C2286",
                "jlcpcb_part_class": "Basic Part",
                "assembly_mode": "SmtBasic",
                "bindings": [
                    { "part_pin": "A", "mcu_signal": "NET_LED1_ANODE", "role": "Passive" },
                    { "part_pin": "K", "mcu_signal": "GND", "role": "Ground" }
                ],
                "props": {}
            },
            {
                "logical_part_id": "led1_r1",
                "designator": "R1",
                "kind": "resistor",
                "tier": "Tier1",
                "lcsc_id": "C21190",
                "jlcpcb_part_class": "Basic Part",
                "assembly_mode": "SmtBasic",
                "value_ohms": 1000,
                "bindings": [
                    { "part_pin": "1", "mcu_signal": "IO4", "role": "Passive" },
                    { "part_pin": "2", "mcu_signal": "NET_LED1_ANODE", "role": "Passive" }
                ],
                "props": { "ohms": "1000" }
            },
            {
                "logical_part_id": "button1",
                "designator": "SW1",
                "kind": "button",
                "tier": "Tier1",
                "lcsc_id": "C318884",
                "jlcpcb_part_class": "Basic Part",
                "assembly_mode": "SmtBasic",
                "bindings": [
                    { "part_pin": "1", "mcu_signal": "IO5", "role": "GpioIn" },
                    { "part_pin": "3", "mcu_signal": "GND", "role": "Ground" }
                ],
                "props": {}
            },
            {
                "logical_part_id": "i2c0_header",
                "designator": "J1",
                "kind": "qwiic_header",
                "tier": "Tier1",
                "lcsc_id": null,
                "jlcpcb_part_class": "DNP",
                "assembly_mode": "HeaderDnp",
                "bindings": [
                    { "part_pin": "3", "mcu_signal": "IO8", "role": "I2cSda" },
                    { "part_pin": "4", "mcu_signal": "IO9", "role": "I2cScl" }
                ],
                "props": {}
            }
        ],
        "nets": [
            { "name": "3V3", "endpoints": ["J1-2", "U1-3V3"] },
            { "name": "GND", "endpoints": ["J1-1", "LED1-K", "SW1-3", "U1-GND"] },
            { "name": "I2C0_SCL", "endpoints": ["J1-4", "U1-IO9"] },
            { "name": "I2C0_SDA", "endpoints": ["J1-3", "U1-IO8"] },
            { "name": "NET_BTN1", "endpoints": ["SW1-1", "U1-IO5"] },
            { "name": "NET_LED1_ANODE", "endpoints": ["LED1-A", "R1-2"] },
            { "name": "NET_LED1_DRV", "endpoints": ["R1-1", "U1-IO4"] }
        ],
        "eda": {
            "backend": "KiCad10",
            "project_name": "esp32s3-devkit-template-r1",
            "project_rel_path": null,
            "netlist_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
            "erc_passed": false,
            "drc_pcb_passed": false,
            "last_generated_at": null,
            "last_synced_at": null,
            "jlcpcb_quote_url": null
        },
        "bom_summary": {
            "total_parts": 4,
            "basic_count": 3,
            "extended_unique_count": 0,
            "dnp_count": 1,
            "estimated_feeder_fee_usd": 0.0
        }
    })
}

fn matching_kicad_netlist(btn_pin_num: &str, btn_pin_name: &str) -> String {
    format!(
        r##"(export (version "E")
  (design
    (source "/tmp/esp32s3-devkit-template.kicad_sch")
    (date "2026-12-16T08:00:00+0000")
    (tool "Eeschema 10.0.9"))
  (components
    (comp (ref "U1")
      (value "ESP32-S3-WROOM-1-N16R8")
      (footprint "RF_Module:ESP32-S3-WROOM-1")
      (property (name "FLS_CoreSupport") (value "no")))
    (comp (ref "U101")
      (value "USBLC6-2SC6")
      (footprint "Package_TO_SOT_SMD:SOT-23-6")
      (property (name "FLS_CoreSupport") (value "yes")))
    (comp (ref "R1")
      (value "1k")
      (footprint "Resistor_SMD:R_0603_1608Metric"))
    (comp (ref "LED1")
      (value "RED_LED")
      (footprint "LED_SMD:LED_0603_1608Metric"))
    (comp (ref "SW1")
      (value "TS-1187A")
      (footprint "Button_Switch_SMD:SW_Push_1P1T_XKB_TS-1187A"))
    (comp (ref "J1")
      (value "Conn_01x04")
      (footprint "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical")))
  (nets
    (net (code "1") (name "GND") (class "Power")
      (node (ref "U1") (pin "1") (pinfunction "GND") (pintype "power_in"))
      (node (ref "U101") (pin "2") (pinfunction "GND") (pintype "power_in"))
      (node (ref "#FLG01") (pin "1") (pinfunction "Power") (pintype "power_out"))
      (node (ref "LED1") (pin "1") (pinfunction "K_1") (pintype "passive"))
      (node (ref "SW1") (pin "3") (pinfunction "3_3") (pintype "passive"))
      (node (ref "J1") (pin "1") (pinfunction "Pin_1_1") (pintype "passive")))
    (net (code "2") (name "3V3") (class "Power")
      (node (ref "U1") (pin "2") (pinfunction "3V3") (pintype "power_in"))
      (node (ref "J1") (pin "2") (pinfunction "Pin_2_2") (pintype "passive")))
    (net (code "3") (name "/NET_LED1_DRV") (class "Default")
      (node (ref "U1") (pin "4") (pinfunction "IO4_4") (pintype "bidirectional"))
      (node (ref "R1") (pin "1") (pinfunction "~") (pintype "passive")))
    (net (code "4") (name "/NET_LED1_ANODE") (class "Default")
      (node (ref "R1") (pin "2") (pinfunction "~") (pintype "passive"))
      (node (ref "LED1") (pin "2") (pinfunction "A_2") (pintype "passive")))
    (net (code "5") (name "/NET_BTN1") (class "Default")
      (node (ref "U1") (pin "{btn_pin_num}") (pinfunction "{btn_pin_name}_{btn_pin_num}") (pintype "bidirectional"))
      (node (ref "SW1") (pin "1") (pinfunction "1_1") (pintype "passive")))
    (net (code "6") (name "/I2C0_SDA") (class "Default")
      (node (ref "U1") (pin "12") (pinfunction "IO8_12") (pintype "bidirectional"))
      (node (ref "J1") (pin "3") (pinfunction "Pin_3_3") (pintype "passive")))
    (net (code "7") (name "/I2C0_SCL") (class "Default")
      (node (ref "U1") (pin "17") (pinfunction "IO9_17") (pintype "bidirectional"))
      (node (ref "J1") (pin "4") (pinfunction "Pin_4_4") (pintype "passive")))))
"##
    )
}

fn write_json(path: &Path, val: &Value) {
    fs::write(path, serde_json::to_string_pretty(val).unwrap()).unwrap();
}

#[test]
fn help_describes_kicad10_and_freerouting_without_legacy_eda() {
    for args in [
        vec!["pcb", "--help"],
        vec!["pcb", "doctor", "--help"],
        vec!["pcb", "lcsc", "--help"],
        vec!["pcb", "generate", "--help"],
        vec!["pcb", "sync", "--help"],
        vec!["pcb", "verify", "--help"],
    ] {
        let out = Command::new(flowctl_bin())
            .args(&args)
            .output()
            .expect("run flowctl --help");
        assert!(
            out.status.success(),
            "help failed for {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let lower = stdout.to_ascii_lowercase();
        assert!(
            !lower.contains("easyeda") && !lower.contains("eprj") && !lower.contains("half_offline"),
            "unexpected legacy EDA reference in `{args:?}` help:\n{stdout}"
        );
    }

    let pcb_help = Command::new(flowctl_bin())
        .args(["pcb", "--help"])
        .output()
        .expect("run flowctl pcb --help");
    let pcb_stdout = String::from_utf8_lossy(&pcb_help.stdout);
    let pcb_lower = pcb_stdout.to_ascii_lowercase();
    assert!(
        pcb_lower.contains("kicad 10") && pcb_lower.contains("freerouting"),
        "expected KiCad 10 and Freerouting in `flowctl pcb --help`, got:\n{pcb_stdout}"
    );
    assert!(
        pcb_stdout.contains("--kicad-dir")
            && pcb_stdout.contains("--kicad-appimage")
            && pcb_stdout.contains("--freerouting-bin"),
        "expected KiCad/Freerouting runtime flags in `flowctl pcb --help`, got:\n{pcb_stdout}"
    );
}

#[test]
fn fork_command_creates_unlocked_r2_preserving_parent_and_designators() {
    let dir = TempDir::new().unwrap();
    let r1_path = dir.path().join("r1.flsboard.json");
    let r2_path = dir.path().join("r2.flsboard.json");
    write_json(&r1_path, &sample_r1_profile_json(true));

    let output = Command::new(flowctl_bin())
        .args([
            "pcb",
            "fork",
            "--from",
            r1_path.to_str().unwrap(),
            "--rev",
            "r2",
            "--out",
            r2_path.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb fork");

    assert!(
        output.status.success(),
        "fork failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let r2: Value = serde_json::from_str(&fs::read_to_string(&r2_path).unwrap()).unwrap();
    assert_eq!(r2["revision"], "r2");
    assert_eq!(r2["parent_revision"], "r1");
    assert_eq!(r2["locked"], false);

    let designators: Vec<&str> = r2["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["designator"].as_str().unwrap())
        .collect();
    assert_eq!(designators, vec!["LED1", "R1", "SW1", "J1"]);
}

#[test]
fn pack_init_and_check_passes_validation() {
    let dir = TempDir::new().unwrap();

    let init_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "pack",
            "init",
            "nrf52840",
            "--out",
            dir.path().to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb pack init");

    assert!(
        init_out.status.success(),
        "pack init failed: stdout={} stderr={}",
        String::from_utf8_lossy(&init_out.stdout),
        String::from_utf8_lossy(&init_out.stderr)
    );

    let pack_dir = dir.path().join("nrf52840");
    assert!(pack_dir.join("pack.json").is_file());

    let check_out = Command::new(flowctl_bin())
        .args(["pcb", "pack", "check", pack_dir.to_str().unwrap()])
        .output()
        .expect("run flowctl pcb pack check");

    assert!(
        check_out.status.success(),
        "pack check failed: stdout={} stderr={}",
        String::from_utf8_lossy(&check_out.stdout),
        String::from_utf8_lossy(&check_out.stderr)
    );
}

#[test]
fn verify_command_exits_zero_on_match_and_nonzero_with_pin_diff_on_mismatch() {
    let dir = TempDir::new().unwrap();
    let profile_path = dir.path().join("board.flsboard.json");
    let matching_net_path = dir.path().join("match.net");
    let mismatch_net_path = dir.path().join("mismatch.net");

    write_json(&profile_path, &sample_r1_profile_json(false));
    fs::write(&matching_net_path, matching_kicad_netlist("5", "IO5")).unwrap();
    fs::write(&mismatch_net_path, matching_kicad_netlist("6", "IO6")).unwrap();

    // Pure-Rust .net parsing must succeed even when KiCad binary discovery points nowhere.
    let ok_out = Command::new(flowctl_bin())
        .env("FLS_KICAD_DIR", "/nonexistent/kicad-10")
        .env("FLS_FREEROUTING_BIN", "/nonexistent/freerouting-cli")
        .args([
            "pcb",
            "verify",
            "--project",
            matching_net_path.to_str().unwrap(),
            "--profile",
            profile_path.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb verify (match)");

    assert!(
        ok_out.status.success(),
        "verify should succeed on matching KiCad .net without KiCad binary: stdout={} stderr={}",
        String::from_utf8_lossy(&ok_out.stdout),
        String::from_utf8_lossy(&ok_out.stderr)
    );

    let bad_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "verify",
            "--project",
            mismatch_net_path.to_str().unwrap(),
            "--profile",
            profile_path.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb verify (mismatch)");

    assert!(
        !bad_out.status.success(),
        "verify must exit non-zero on netlist mismatch"
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&bad_out.stdout),
        String::from_utf8_lossy(&bad_out.stderr)
    );
    assert!(
        combined.contains("NET_BTN1") && combined.contains("U1-IO5") && combined.contains("U1-IO6"),
        "expected exact pin diff mentioning NET_BTN1, U1-IO5, U1-IO6; got:\n{combined}"
    );
}

#[test]
fn sync_command_updates_eda_sha_starter_pins_and_rejects_pin_hazards() {
    let dir = TempDir::new().unwrap();
    let profile_path = dir.path().join("board.flsboard.json");
    let valid_swap_net = dir.path().join("swap_io6.net");
    let hazard_net = dir.path().join("hazard_io0.net");
    let starter_dir = dir.path().join("starter");
    fs::create_dir_all(starter_dir.join("boards/src")).unwrap();
    let pins_rs_path = starter_dir.join("boards/src/generated_pins.rs");
    fs::write(&pins_rs_path, "// initial\n").unwrap();

    write_json(&profile_path, &sample_r1_profile_json(false));
    fs::write(&valid_swap_net, matching_kicad_netlist("6", "IO6")).unwrap();
    fs::write(&hazard_net, matching_kicad_netlist("27", "IO0")).unwrap();

    // Pure-Rust .net parsing must succeed even when KiCad binary discovery points nowhere.
    let ok_out = Command::new(flowctl_bin())
        .env("FLS_KICAD_DIR", "/nonexistent/kicad-10")
        .env("FLS_FREEROUTING_BIN", "/nonexistent/freerouting-cli")
        .args([
            "pcb",
            "sync",
            "--profile",
            profile_path.to_str().unwrap(),
            "--project",
            valid_swap_net.to_str().unwrap(),
            "--starter-dir",
            starter_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb sync (valid swap)");

    assert!(
        ok_out.status.success(),
        "sync should succeed on valid KiCad .net swap without KiCad binary: stdout={} stderr={}",
        String::from_utf8_lossy(&ok_out.stdout),
        String::from_utf8_lossy(&ok_out.stderr)
    );

    let updated_profile: Value =
        serde_json::from_str(&fs::read_to_string(&profile_path).unwrap()).unwrap();
    let updated_sha = updated_profile["eda"]["netlist_sha256"]
        .as_str()
        .expect("eda.netlist_sha256 string");
    assert_eq!(updated_sha.len(), 64);
    assert_ne!(
        updated_sha,
        "0000000000000000000000000000000000000000000000000000000000000000"
    );

    let pins_rs = fs::read_to_string(&pins_rs_path).unwrap();
    assert!(
        pins_rs.contains("pub const BTN1_PIN: u8 = 6;"),
        "expected BTN1_PIN updated to 6, got:\n{pins_rs}"
    );

    let bad_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "sync",
            "--profile",
            profile_path.to_str().unwrap(),
            "--project",
            hazard_net.to_str().unwrap(),
            "--starter-dir",
            starter_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb sync (pin hazard)");

    assert!(
        !bad_out.status.success(),
        "sync must exit non-zero on strapping pin hazard IO0"
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&bad_out.stdout),
        String::from_utf8_lossy(&bad_out.stderr)
    );
    assert!(
        combined.contains("IO0") && combined.contains("Strapping"),
        "expected hazard details for IO0/Strapping, got:\n{combined}"
    );
    // Ensure generated_pins.rs was NOT overwritten with hazardous pin
    let pins_after = fs::read_to_string(&pins_rs_path).unwrap();
    assert!(pins_after.contains("pub const BTN1_PIN: u8 = 6;"));
}

#[test]
fn doctor_missing_runtime_prints_kicad_and_freerouting_instructions() {
    let out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "doctor",
            "--kicad-dir",
            "/nonexistent/path/to/kicad-10",
            "--freerouting-bin",
            "/nonexistent/path/to/freerouting-cli",
        ])
        .output()
        .expect("run flowctl pcb doctor");

    assert!(!out.status.success(), "doctor must fail when runtime missing");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lower = combined.to_ascii_lowercase();
    assert!(
        lower.contains("kicad") && lower.contains("freerouting"),
        "expected KiCad 10 + Freerouting install instructions, got:\n{combined}"
    );
    assert!(
        !lower.contains("easyeda") && !lower.contains("half_offline"),
        "must not mention EasyEDA or HALF_OFFLINE, got:\n{combined}"
    );
}

#[test]
fn lcsc_offline_curated_lookup_prints_basic_part() {
    let out = Command::new(flowctl_bin())
        .env("FLS_LCSC_OFFLINE", "1")
        .args(["pcb", "lcsc", "--id", "C2286"])
        .output()
        .expect("run flowctl pcb lcsc");

    assert!(
        out.status.success(),
        "lcsc offline lookup failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("C2286") && stdout.contains("Basic Part"),
        "expected C2286 Basic Part in output, got:\n{stdout}"
    );
}
