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
        "easyeda": {
            "project_name": "esp32s3-devkit-template-r1",
            "eprj3_rel_path": null,
            "netlist_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
            "drc_sch_passed": false,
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

fn matching_protel2_netlist(btn_pin_num: &str, btn_pin_name: &str) -> String {
    format!(
        "\
[
U1
ESP32-S3-WROOM-1
]
[
LED1
LED-0603
]
[
R1
RES-0603
]
[
SW1
SW-SMD
]
[
J1
CONN-4P
]
(
3V3
U1-2 ESP32-S3-WROOM-1-3V3 Power
J1-2 CONN-4P-2 Passive
)
(
GND
U1-1 ESP32-S3-WROOM-1-GND Power
LED1-K LED-0603-K Passive
SW1-3 SW-SMD-3 Passive
J1-1 CONN-4P-1 Passive
)
(
NET_LED1_DRV
U1-4 ESP32-S3-WROOM-1-IO4 Bidirectional
R1-1 RES-0603-1 Passive
)
(
NET_LED1_ANODE
R1-2 RES-0603-2 Passive
LED1-A LED-0603-A Passive
)
(
NET_BTN1
U1-{btn_pin_num} ESP32-S3-WROOM-1-{btn_pin_name} Bidirectional
SW1-1 SW-SMD-1 Passive
)
(
I2C0_SDA
U1-12 ESP32-S3-WROOM-1-IO8 Bidirectional
J1-3 CONN-4P-3 Passive
)
(
I2C0_SCL
U1-17 ESP32-S3-WROOM-1-IO9 Bidirectional
J1-4 CONN-4P-4 Passive
)
"
    )
}

fn write_json(path: &Path, val: &Value) {
    fs::write(path, serde_json::to_string_pretty(val).unwrap()).unwrap();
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
    fs::write(&matching_net_path, matching_protel2_netlist("5", "IO5")).unwrap();
    fs::write(&mismatch_net_path, matching_protel2_netlist("6", "IO6")).unwrap();

    let ok_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "verify",
            "--net",
            matching_net_path.to_str().unwrap(),
            "--profile",
            profile_path.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb verify (match)");

    assert!(
        ok_out.status.success(),
        "verify should succeed on matching netlist: stdout={} stderr={}",
        String::from_utf8_lossy(&ok_out.stdout),
        String::from_utf8_lossy(&ok_out.stderr)
    );

    let bad_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "verify",
            "--net",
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
fn sync_command_updates_starter_pins_and_rejects_pin_hazards() {
    let dir = TempDir::new().unwrap();
    let profile_path = dir.path().join("board.flsboard.json");
    let valid_swap_net = dir.path().join("swap_io6.net");
    let hazard_net = dir.path().join("hazard_io0.net");
    let starter_dir = dir.path().join("starter");
    fs::create_dir_all(starter_dir.join("boards/src")).unwrap();
    let pins_rs_path = starter_dir.join("boards/src/generated_pins.rs");
    fs::write(&pins_rs_path, "// initial\n").unwrap();

    write_json(&profile_path, &sample_r1_profile_json(false));
    fs::write(&valid_swap_net, matching_protel2_netlist("6", "IO6")).unwrap();
    fs::write(&hazard_net, matching_protel2_netlist("27", "IO0")).unwrap();

    let ok_out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "sync",
            "--profile",
            profile_path.to_str().unwrap(),
            "--net",
            valid_swap_net.to_str().unwrap(),
            "--starter-dir",
            starter_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run flowctl pcb sync (valid swap)");

    assert!(
        ok_out.status.success(),
        "sync should succeed on valid pin swap: stdout={} stderr={}",
        String::from_utf8_lossy(&ok_out.stdout),
        String::from_utf8_lossy(&ok_out.stderr)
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
            "--net",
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
fn doctor_missing_binary_prints_install_and_half_offline_instructions() {
    let out = Command::new(flowctl_bin())
        .args([
            "pcb",
            "doctor",
            "--easyeda-bin",
            "/nonexistent/path/to/easyeda-pro",
        ])
        .output()
        .expect("run flowctl pcb doctor");

    assert!(!out.status.success(), "doctor must fail when binary missing");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("HALF_OFFLINE") && combined.to_ascii_lowercase().contains("easyeda"),
        "expected install + HALF_OFFLINE instructions, got:\n{combined}"
    );
}
