use std::{fs, path::Path, process::Command};

fn exporter(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_codex-sessions-view"));
    cmd.current_dir(dir)
        .env("CODEX_HOME", dir)
        .arg("--config")
        .arg("单价 配置.json")
        .arg("--export")
        .arg("导出 明细.csv");
    cmd
}

#[test]
fn exports_default_home_including_unicode_and_spaces() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("本机 目录");
    fs::create_dir_all(dir.join("sessions/2026/01")).unwrap();
    fs::write(
        dir.join("单价 配置.json"),
        include_str!("fixtures/demo-prices.json"),
    )
    .unwrap();
    let line = r#"{"timestamp":1,"type":"token_usage_record","payload":{"model":"gpt-6.1-sol","usage":{"input_tokens":55000,"cached_input_tokens":50000,"output_tokens":1000}}}"#;
    fs::write(dir.join("sessions/2026/01/会话 1.JSONL"), line).unwrap();
    fs::write(dir.join("unrelated.jsonl"), line).unwrap();
    let result = exporter(&dir).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let csv = fs::read(dir.join("导出 明细.csv")).unwrap();
    assert!(csv.starts_with(b"\xef\xbb\xbf"));
    let mut reader = csv::Reader::from_reader(csv.as_slice());
    assert_eq!(reader.headers().unwrap().len(), 21);
    let mut rows = reader.records();
    let row = rows.next().unwrap().unwrap();
    assert_eq!(&row[13], "0.025");
    assert!(row[16].ends_with("会话 1.JSONL"));
    assert!(rows.next().is_none());
}

#[test]
fn errors_leave_the_previous_export_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let output = dir.join("导出 明细.csv");
    let config = dir.join("单价 配置.json");
    fs::write(&output, "keep").unwrap();
    fs::write(&config, "{").unwrap();
    let run = |path: &str| {
        let result = exporter(dir).args(["--sessions", path]).output().unwrap();
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(&output).unwrap(), "keep");
    };
    run(".");
    fs::write(&config, r#"{"models":{}}"#).unwrap();
    run("missing.jsonl");
    run("单价 配置.json");
}
