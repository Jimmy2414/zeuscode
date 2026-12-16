use serde_json::json;
use zeus_lsp::jsonrpc::{classify, encode, Decoder, Incoming};

#[test]
fn encode_counts_bytes_not_chars() {
    let bytes = encode(&json!({"m": "ñ"}));
    let text = String::from_utf8(bytes).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    assert_eq!(head, format!("Content-Length: {}", body.len()));
    assert_eq!(body.len(), r#"{"m":"ñ"}"#.len());
}

#[test]
fn decodes_message_split_in_three_pushes() {
    let all = encode(&json!({"jsonrpc": "2.0", "id": 1, "result": 7}));
    let mut d = Decoder::default();
    assert!(d.push(&all[..5]).is_empty());
    assert!(d.push(&all[5..25]).is_empty());
    let out = d.push(&all[25..]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].as_ref().unwrap()["result"], 7);
}

#[test]
fn decodes_two_messages_in_one_push() {
    let mut all = encode(&json!({"id": 1}));
    all.extend(encode(&json!({"id": 2})));
    let out = Decoder::default().push(&all);
    assert_eq!(out.len(), 2);
    assert_eq!(out[1].as_ref().unwrap()["id"], 2);
}

#[test]
fn ignores_content_type_header() {
    let body = r#"{"id":3}"#;
    let raw = format!("Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let out = Decoder::default().push(raw.as_bytes());
    assert_eq!(out[0].as_ref().unwrap()["id"], 3);
}

#[test]
fn bad_json_is_error_and_next_message_still_decodes() {
    let mut raw = b"Content-Length: 3\r\n\r\n{x}".to_vec();
    raw.extend(encode(&json!({"id": 9})));
    let out = Decoder::default().push(&raw);
    assert_eq!(out.len(), 2);
    assert!(out[0].is_err());
    assert_eq!(out[1].as_ref().unwrap()["id"], 9);
}

#[test]
fn classifies_response_error_notification_and_server_request() {
    assert!(matches!(classify(json!({"id": 4, "result": {"a": 1}})), Some(Incoming::Response { id: 4, result: Ok(_) })));
    assert!(matches!(
        classify(json!({"id": 5, "error": {"code": -32601, "message": "nope"}})),
        Some(Incoming::Response { id: 5, result: Err(ref m) }) if m.contains("nope")
    ));
    assert!(matches!(
        classify(json!({"method": "textDocument/publishDiagnostics", "params": {}})),
        Some(Incoming::Notification { ref method, .. }) if method == "textDocument/publishDiagnostics"
    ));
    assert!(matches!(
        classify(json!({"id": "abc", "method": "workspace/configuration", "params": {}})),
        Some(Incoming::Request { ref method, .. }) if method == "workspace/configuration"
    ));
}
