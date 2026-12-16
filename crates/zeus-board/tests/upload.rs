use zeus_board::{compile_and_upload, upload, BoardError, DetectedPort, ProjectPrefs, UploadOutcome};
use zeus_core::testutil::TempDir;
use zeus_core::{CmdOutput, FakeRunner};

const OLD: &str = "arduino:avr:nano:cpu=atmega328old";

fn sketch() -> TempDir {
    let t = TempDir::new("blink");
    std::fs::write(t.path().join("blink.ino"), "").unwrap();
    t
}

fn ch340() -> DetectedPort {
    DetectedPort { address: "COM6".into(), vid: Some(0x1A86), pid: Some(0x7523), fqbn: None, board_name: None }
}

fn uno() -> DetectedPort {
    DetectedPort { address: "COM3".into(), vid: Some(0x2341), pid: Some(0x0043), fqbn: Some("arduino:avr:uno".into()), board_name: Some("Arduino Uno".into()) }
}

fn ok() -> CmdOutput {
    CmdOutput::default()
}

fn not_in_sync() -> CmdOutput {
    CmdOutput { status: 1, stdout: String::new(), stderr: "avrdude: stk500_getsync() attempt 10 of 10: not in sync: resp=0x00\n".into() }
}

fn fqbn_of(call: &(String, Vec<String>)) -> String {
    let a = &call.1;
    a[a.iter().position(|x| x == "--fqbn").unwrap() + 1].clone()
}

#[test]
fn nano_retries_with_old_bootloader_and_remembers() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], ok());
    f.expect("arduino-cli", &["upload"], not_in_sync());
    f.expect("arduino-cli", &["compile"], ok());
    f.expect("arduino-cli", &["upload"], ok());
    let out = compile_and_upload(&f, t.path(), &ch340()).unwrap();
    assert_eq!(out, UploadOutcome::OkAfterOldBootloader);
    assert_eq!(ProjectPrefs::load(t.path()).fqbn.as_deref(), Some(OLD));
    assert_eq!(fqbn_of(&f.calls()[3]), OLD);
}

#[test]
fn uno_failure_does_not_retry() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["upload"], not_in_sync());
    assert!(matches!(upload(&f, t.path(), &uno(), "arduino:avr:uno"), Err(BoardError::Upload(_))));
    assert_eq!(f.calls().iter().filter(|c| c.1[0] == "upload").count(), 1);
}

#[test]
fn upload_ok_reports_fqbn_and_port() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["upload"], ok());
    assert_eq!(upload(&f, t.path(), &uno(), "arduino:avr:uno").unwrap(), UploadOutcome::Ok { fqbn: "arduino:avr:uno".into() });
    let a = &f.calls()[0].1;
    assert!(a.windows(2).any(|w| w[0] == "-p" && w[1] == "COM3"));
    assert!(a.contains(&"--input-dir".to_string()));
}

#[test]
fn remembered_fqbn_is_used_first() {
    let t = sketch();
    ProjectPrefs { fqbn: Some(OLD.into()), port: None }.save(t.path()).unwrap();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], ok());
    f.expect("arduino-cli", &["upload"], ok());
    compile_and_upload(&f, t.path(), &ch340()).unwrap();
    assert_eq!(fqbn_of(&f.calls()[0]), OLD);
}

#[test]
fn compile_error_stops_before_upload() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], CmdOutput { status: 1, stdout: String::new(), stderr: "blink.ino:1:1: error: boom\n".into() });
    assert!(matches!(compile_and_upload(&f, t.path(), &uno()), Err(BoardError::Compile(_))));
    assert!(f.calls().iter().all(|c| c.1[0] != "upload"));
}

#[test]
fn unknown_board_without_fqbn_is_clear_error() {
    let t = sketch();
    let f = FakeRunner::new();
    let p = DetectedPort { address: "COM8".into(), vid: Some(0x1234), pid: Some(0x5678), fqbn: None, board_name: None };
    assert!(matches!(compile_and_upload(&f, t.path(), &p), Err(BoardError::UnknownBoard(ref a)) if a == "COM8"));
}

#[test]
fn prefs_default_when_missing() {
    let t = sketch();
    assert_eq!(ProjectPrefs::load(t.path()), ProjectPrefs::default());
}
