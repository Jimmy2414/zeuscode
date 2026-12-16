use zeus_board::{choose_port, default_fqbn, list_ports, PortChoice};
use zeus_core::{CmdOutput, FakeRunner};

fn ports_from(fixture: &str) -> Vec<zeus_board::DetectedPort> {
    let json = std::fs::read_to_string(format!("tests/fixtures/{fixture}")).unwrap();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["board", "list"], CmdOutput { status: 0, stdout: json, stderr: String::new() });
    list_ports(&f).unwrap()
}

#[test]
fn parses_uno() {
    let p = ports_from("board_list_uno.json");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].address, "COM3");
    assert_eq!(p[0].vid, Some(0x2341));
    assert_eq!(p[0].fqbn.as_deref(), Some("arduino:avr:uno"));
    assert_eq!(p[0].board_name.as_deref(), Some("Arduino Uno"));
}

#[test]
fn ch340_clone_defaults_to_nano() {
    let p = ports_from("board_list_ch340.json");
    let ch = p.iter().find(|p| p.address == "COM6").unwrap();
    assert!(ch.is_ch340());
    assert_eq!(default_fqbn(ch).as_deref(), Some("arduino:avr:nano"));
}

#[test]
fn port_without_usb_ids_is_ignored() {
    // COM1 is a built-in motherboard port: no vid/pid and no board → not offered.
    let p = ports_from("board_list_ch340.json");
    assert!(p.iter().all(|p| p.address != "COM1"));
}

#[test]
fn no_board_is_none() {
    assert!(matches!(choose_port(ports_from("board_list_empty.json")), PortChoice::None));
}

#[test]
fn one_board_is_chosen() {
    assert!(matches!(choose_port(ports_from("board_list_uno.json")), PortChoice::One(ref p) if p.address == "COM3"));
}

#[test]
fn two_boards_ask_user_and_network_is_skipped() {
    match choose_port(ports_from("board_list_two.json")) {
        PortChoice::Many(v) => assert_eq!(v.len(), 2),
        _ => panic!("expected Many"),
    }
}

#[test]
fn missing_cli_is_tool_error() {
    let f = FakeRunner::new();
    assert!(matches!(list_ports(&f), Err(zeus_board::BoardError::Tool(zeus_core::ToolError::ToolMissing(_)))));
}
