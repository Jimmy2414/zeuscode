use zeus_core::{t, CmdOutput, CommandRunner, FakeRunner, Lang, SystemRunner, ToolError};

#[test]
fn missing_tool_is_typed_error() {
    let r = SystemRunner { tool_dirs: vec![] };
    let e = r.run("zeus-no-existe-xyz", &[], None).unwrap_err();
    assert!(matches!(e, ToolError::ToolMissing(ref n) if n == "zeus-no-existe-xyz"));
}

#[test]
fn fake_runner_replays_in_order() {
    let f = FakeRunner::new();
    f.expect("git", &["status"], CmdOutput { status: 0, stdout: "1".into(), stderr: String::new() });
    f.expect("git", &["status"], CmdOutput { status: 0, stdout: "2".into(), stderr: String::new() });
    let args = vec!["status".to_string()];
    assert_eq!(f.run("git", &args, None).unwrap().stdout, "1");
    assert_eq!(f.run("git", &args, None).unwrap().stdout, "2");
    assert_eq!(f.calls().len(), 2);
}

#[test]
fn fake_runner_without_expectation_is_tool_missing() {
    let f = FakeRunner::new();
    assert!(matches!(f.run("arduino-cli", &[], None), Err(ToolError::ToolMissing(_))));
}

#[test]
fn crlf_is_normalized() {
    let r = SystemRunner { tool_dirs: vec![] };
    let args: Vec<String> = ["/C", "echo a&echo b"].iter().map(|s| s.to_string()).collect();
    let out = r.run("cmd", &args, None).unwrap();
    assert_eq!(out.stdout, "a\nb\n");
}

#[test]
fn i18n_falls_back() {
    assert_eq!(t(Lang::Es, "board.none"), "Conectá la placa por USB");
    assert_eq!(t(Lang::En, "board.none"), "Connect the board via USB");
    assert_eq!(t(Lang::En, "solo.es"), t(Lang::Es, "solo.es"));
    assert_eq!(t(Lang::Es, "no.existe"), "no.existe");
}

#[test]
fn missing_cwd_is_io_not_tool_missing() {
    let r = SystemRunner::default();
    let e = r
        .run("cmd", &["/C".to_string(), "echo".to_string()], Some(std::path::Path::new("C:/zeus-no-existe-xyz")))
        .unwrap_err();
    assert!(matches!(e, ToolError::Io(ref m) if m.contains("zeus-no-existe-xyz")), "got {e:?}");
}
