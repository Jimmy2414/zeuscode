use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;
use zeus_lsp::client::LspClient;
use zeus_lsp::jsonrpc::{encode, Decoder};

/// A fake server: returns (client, a channel of messages the client sent, a writer to send to the client).
fn setup() -> (LspClient, mpsc::Receiver<Value>, std::io::PipeWriter, mpsc::Receiver<(String, Value)>) {
    let (client_reads, server_writes) = std::io::pipe().unwrap();
    let (mut server_reads, client_writes) = std::io::pipe().unwrap();
    let (sent_tx, sent_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut d = Decoder::default();
        let mut buf = [0u8; 4096];
        while let Ok(n) = server_reads.read(&mut buf) {
            if n == 0 {
                break;
            }
            for m in d.push(&buf[..n]) {
                let _ = sent_tx.send(m.unwrap());
            }
        }
    });
    let (note_tx, note_rx) = mpsc::channel();
    let client = LspClient::start(client_reads, client_writes, move |m, p| {
        let _ = note_tx.send((m, p));
    });
    (client, sent_rx, server_writes, note_rx)
}

fn recv(rx: &mpsc::Receiver<Value>) -> Value {
    rx.recv_timeout(Duration::from_secs(5)).expect("message from client")
}

#[test]
fn request_gets_its_own_response_even_out_of_order() {
    let (client, sent, mut server, _) = setup();
    let r1 = client.request("a", json!({}));
    let r2 = client.request("b", json!({}));
    let id1 = recv(&sent)["id"].clone();
    let id2 = recv(&sent)["id"].clone();
    server.write_all(&encode(&json!({"jsonrpc": "2.0", "id": id2, "result": "dos"}))).unwrap();
    server.write_all(&encode(&json!({"jsonrpc": "2.0", "id": id1, "result": "uno"}))).unwrap();
    assert_eq!(r1.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), "uno");
    assert_eq!(r2.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), "dos");
}

#[test]
fn notifications_reach_callback() {
    let (_client, _sent, mut server, notes) = setup();
    server
        .write_all(&encode(&json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": "file:///x"}})))
        .unwrap();
    let (m, p) = notes.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(m, "textDocument/publishDiagnostics");
    assert_eq!(p["uri"], "file:///x");
}

#[test]
fn server_requests_are_answered_with_null() {
    let (_client, sent, mut server, _) = setup();
    server.write_all(&encode(&json!({"jsonrpc": "2.0", "id": "cfg-1", "method": "workspace/configuration", "params": {}}))).unwrap();
    let answer = recv(&sent);
    assert_eq!(answer["id"], "cfg-1");
    assert!(answer.get("result").is_some());
    assert!(answer.get("method").is_none());
}

#[test]
fn pending_requests_fail_when_server_dies() {
    let (client, sent, server, notes) = setup();
    let r = client.request("slow", json!({}));
    let _ = recv(&sent);
    drop(server); // EOF on the client's reader
    assert!(r.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
    let (m, _) = notes.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(m, "$/zeus/closed");
    assert!(!client.is_alive());
}

#[test]
fn requests_after_death_fail_immediately() {
    let (client, _sent, server, notes) = setup();
    drop(server);
    let _ = notes.recv_timeout(Duration::from_secs(5));
    let r = client.request("x", json!({}));
    assert!(r.recv_timeout(Duration::from_millis(500)).unwrap().is_err());
    assert!(client.notify("y", json!({})).is_err());
}

#[test]
fn request_blocking_times_out() {
    let (client, _sent, _server, _) = setup();
    let e = client.request_blocking("never", json!({}), Duration::from_millis(200)).unwrap_err();
    assert!(e.contains("timeout"), "{e}");
}

#[test]
fn a_server_that_stops_reading_never_blocks_the_caller() {
    // The server never reads its stdin: the pipe buffer fills up.
    let (client_reads, _server_writes) = std::io::pipe().unwrap();
    let (_server_reads_never, client_writes) = std::io::pipe().unwrap();
    let client = LspClient::start(client_reads, client_writes, |_, _| {});
    let big = "x".repeat(256 * 1024);
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..8 {
            let _ = client.notify("textDocument/didChange", json!({"text": big}));
        }
        let _ = client.request("textDocument/completion", json!({}));
        let _ = done_tx.send(());
        std::mem::forget(client);
    });
    assert!(done_rx.recv_timeout(Duration::from_secs(2)).is_ok(), "notify/request blocked on a full pipe");
}

#[test]
fn messages_keep_their_order() {
    let (client, sent, _w, _n) = setup();
    client.notify("textDocument/didChange", json!({"n": 1})).unwrap();
    let _ = client.request("textDocument/completion", json!({}));
    client.notify("textDocument/didChange", json!({"n": 2})).unwrap();
    assert_eq!(recv(&sent)["params"]["n"], 1);
    assert_eq!(recv(&sent)["method"], "textDocument/completion");
    assert_eq!(recv(&sent)["params"]["n"], 2);
}
