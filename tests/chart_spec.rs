use flowctl::commands::deploy::{parse_chart_spec, parse_charts, ChartSpecArg};
use std::path::PathBuf;

#[test]
fn test_parse_single_chart_with_smc_only() {
    let spec = parse_chart_spec("blink=blink.smc").expect("valid chart spec");
    assert_eq!(
        spec,
        ChartSpecArg {
            name: "blink".to_string(),
            smc_path: PathBuf::from("blink.smc"),
        }
    );
}

#[test]
fn test_parse_charts_valid_multi() {
    let raw = vec![
        "c1=c1.smc".to_string(),
        "c2=charts/c2.smc".to_string(),
        "c3=c3.smc".to_string(),
    ];
    let charts = parse_charts(&raw).expect("valid 3 charts");
    assert_eq!(charts.len(), 3);
    assert_eq!(charts[0].name, "c1");
    assert_eq!(charts[1].name, "c2");
    assert_eq!(charts[1].smc_path, PathBuf::from("charts/c2.smc"));
    assert_eq!(charts[2].name, "c3");
}

#[test]
fn test_parse_charts_capacity_bounds() {
    // 0 charts rejected
    assert!(parse_charts(&[]).is_err());

    // 8 charts accepted
    let eight: Vec<String> = (0..8).map(|i| format!("ch{i}=ch{i}.smc")).collect();
    assert_eq!(parse_charts(&eight).unwrap().len(), 8);

    // 9 charts rejected (limit 1..=8)
    let nine: Vec<String> = (0..9).map(|i| format!("ch{i}=ch{i}.smc")).collect();
    assert!(parse_charts(&nine).is_err());
}

#[test]
fn test_parse_chart_rejects_malformed_specs() {
    // Missing '='
    assert!(parse_chart_spec("bad_spec").is_err());
    // Empty name
    assert!(parse_chart_spec("=file.smc").is_err());
    // Empty path
    assert!(parse_chart_spec("name=").is_err());
    // Duplicate chart names rejected
    let dups = vec!["pump=p1.smc".to_string(), "pump=p2.smc".to_string()];
    assert!(parse_charts(&dups).is_err());
}
