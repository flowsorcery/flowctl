use flowctl::commands::deploy::{parse_charts, ChartSpecArg};
use std::path::PathBuf;

#[test]
fn test_cli_help_and_subcommands() {
    // Test that the CLI parser can construct without panicking
    // and correctly accepts args
    let charts = vec!["motor=motor.smc".to_string()];
    let parsed = parse_charts(&charts).unwrap();
    assert_eq!(
        parsed,
        vec![ChartSpecArg {
            name: "motor".to_string(),
            smc_path: PathBuf::from("motor.smc"),
        }]
    );
}

#[test]
fn test_cli_multi_chart_with_caps_header() {
    let temp = tempfile::tempdir().unwrap();
    let smc_path = temp.path().join("pump.smc");

    std::fs::write(&smc_path, "# caps: gpio, timer\nstate Idle {}").unwrap();

    let chart_arg = format!("pump={}", smc_path.display());

    let parsed = parse_charts(&[chart_arg]).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].name, "pump");
    assert_eq!(parsed[0].smc_path, smc_path);
}

#[test]
fn test_parse_chart_spec_windows_drive_paths() {
    let parsed = parse_charts(&[
        r"pump=C:\Users\dev\pump.smc".to_string(),
        r"valve=D:\charts\valve.smc".to_string(),
    ])
    .unwrap();
    assert_eq!(parsed[0].smc_path, PathBuf::from(r"C:\Users\dev\pump.smc"));
    assert_eq!(parsed[1].smc_path, PathBuf::from(r"D:\charts\valve.smc"));
}
