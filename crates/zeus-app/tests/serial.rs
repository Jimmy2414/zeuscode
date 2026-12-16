use zeus_app::model::serial::{MonitorCoordinator, SerialBuffer, BAUD_RATES, DEFAULT_BAUD};

fn lines(b: &SerialBuffer) -> Vec<String> {
    b.lines().map(str::to_string).collect()
}

#[test]
fn splits_lines_and_strips_cr() {
    let mut b = SerialBuffer::new(100);
    b.push_bytes(b"a\r\nb\r\nc");
    assert_eq!(lines(&b), vec!["a", "b"]);
    assert_eq!(b.partial(), "c");
}

#[test]
fn joins_partial_across_pushes() {
    let mut b = SerialBuffer::new(100);
    b.push_bytes(b"dist");
    b.push_bytes(b"ancia: 12\n");
    assert_eq!(lines(&b), vec!["distancia: 12"]);
    assert_eq!(b.partial(), "");
}

#[test]
fn drops_oldest_beyond_max() {
    let mut b = SerialBuffer::new(3);
    b.push_bytes(b"1\n2\n3\n4\n5\n");
    assert_eq!(lines(&b), vec!["3", "4", "5"]);
}

#[test]
fn invalid_utf8_does_not_panic() {
    let mut b = SerialBuffer::new(10);
    b.push_bytes(&[0xff, 0xfe, b'o', b'k', b'\n']);
    assert_eq!(lines(&b).len(), 1);
    assert!(lines(&b)[0].ends_with("ok"));
}

#[test]
fn clear_empties_everything() {
    let mut b = SerialBuffer::new(10);
    b.push_bytes(b"a\nb");
    b.clear();
    assert!(lines(&b).is_empty());
    assert_eq!(b.partial(), "");
}

#[test]
fn baud_defaults() {
    assert_eq!(DEFAULT_BAUD, 9600);
    assert!(BAUD_RATES.contains(&115200));
}

#[test]
fn monitor_closed_for_upload_and_reopened() {
    let mut c = MonitorCoordinator::default();
    c.opened("COM6");
    assert!(c.before_upload("COM6"));
    assert_eq!(c.after_upload(), Some("COM6".to_string()));
    assert_eq!(c.after_upload(), None);
}

#[test]
fn monitor_on_other_port_is_left_alone() {
    let mut c = MonitorCoordinator::default();
    c.opened("COM3");
    assert!(!c.before_upload("COM6"));
    assert_eq!(c.after_upload(), None);
}
