use zeus_board::{arduino_cli_config, ensure_cores, monitor_command, write_config, RP2040_INDEX_URL};
use zeus_core::testutil::TempDir;
use zeus_core::{CmdOutput, FakeRunner};

fn out(s: &str) -> CmdOutput {
    CmdOutput { status: 0, stdout: s.into(), stderr: String::new() }
}

#[test]
fn installs_only_missing_cores() {
    let d = TempDir::new("zeus data");
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["core", "list"], out(r#"{"platforms":[{"id":"arduino:avr","installed_version":"1.8.6"}]}"#));
    f.expect("arduino-cli", &["core", "update-index"], out(""));
    f.expect("arduino-cli", &["core", "install"], out(""));
    ensure_cores(&f, d.path()).unwrap();
    let installs: Vec<String> = f.calls().into_iter().filter(|c| c.1[..2] == ["core".to_string(), "install".to_string()]).map(|c| c.1[2].clone()).collect();
    assert_eq!(installs, vec!["rp2040:rp2040".to_string()]);
}

#[test]
fn nothing_to_install_skips_update_index() {
    let d = TempDir::new("data");
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["core", "list"], out(r#"{"platforms":[{"id":"arduino:avr"},{"id":"rp2040:rp2040"}]}"#));
    ensure_cores(&f, d.path()).unwrap();
    assert_eq!(f.calls().len(), 1);
}

#[test]
fn every_call_uses_config_file() {
    let d = TempDir::new("data");
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["core", "list"], out(r#"{"platforms":[]}"#));
    f.expect("arduino-cli", &["core", "update-index"], out(""));
    f.expect("arduino-cli", &["core", "install"], out(""));
    f.expect("arduino-cli", &["core", "install"], out(""));
    ensure_cores(&f, d.path()).unwrap();
    let cfg = arduino_cli_config(d.path()).to_string_lossy().into_owned();
    assert_eq!(f.calls().len(), 4);
    assert!(f.calls().iter().all(|c| c.1.windows(2).any(|w| w[0] == "--config-file" && w[1] == cfg)));
}

#[test]
fn config_has_pico_url_and_user_dirs() {
    let d = TempDir::new("Juan Muñoz's data");
    write_config(d.path()).unwrap();
    let yaml = std::fs::read_to_string(arduino_cli_config(d.path())).unwrap();
    assert!(yaml.contains(RP2040_INDEX_URL));
    assert!(yaml.contains("Juan Muñoz''s data"), "single quotes must be escaped in YAML: {yaml}");
}

#[test]
fn monitor_args_use_zeus_config() {
    let d = TempDir::new("data");
    let a = monitor_command("COM6", 9600, d.path());
    assert_eq!(a[..5], ["monitor".to_string(), "-p".into(), "COM6".into(), "--config".into(), "baudrate=9600".into()]);
    assert_eq!(a[5..], ["--config-file".to_string(), arduino_cli_config(d.path()).to_string_lossy().into_owned()]);
}

#[test]
fn arduino_cli_wrapper_adds_config_once() {
    use zeus_board::ArduinoCli;
    use zeus_core::CommandRunner;
    let d = TempDir::new("data");
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["board"], out("{}"));
    f.expect("arduino-cli", &["core"], out("{}"));
    f.expect("git", &["status"], out(""));
    let cli = ArduinoCli::new(&f, d.path());
    let cfg = arduino_cli_config(d.path()).to_string_lossy().into_owned();
    cli.run("arduino-cli", &["board".into(), "list".into()], None).unwrap();
    cli.run("arduino-cli", &["core".into(), "list".into(), "--config-file".into(), cfg.clone()], None).unwrap();
    cli.run("git", &["status".into()], None).unwrap();
    let calls = f.calls();
    assert_eq!(calls[0].1, vec!["board".to_string(), "list".into(), "--config-file".into(), cfg.clone()]);
    assert_eq!(calls[1].1.iter().filter(|a| *a == "--config-file").count(), 1);
    assert_eq!(calls[2].1, vec!["status".to_string()]);
}
