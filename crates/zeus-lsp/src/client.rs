//! A small LSP client over any byte pipe (a server's stdin/stdout), with a reader thread.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::jsonrpc::{classify, encode, Decoder, Incoming};

type Pending = Arc<Mutex<HashMap<i64, Sender<Result<Value, String>>>>>;
/// Frames for the writer thread: one FIFO keeps every message in order and nobody blocks on a full pipe.
type Writer = Sender<Vec<u8>>;

pub const CLOSED: &str = "$/zeus/closed";

pub struct LspClient {
    writer: Writer,
    pending: Pending,
    next_id: AtomicI64,
    alive: Arc<AtomicBool>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn send(writer: &Writer, msg: &Value) -> Result<(), String> {
    writer.send(encode(msg)).map_err(|_| "server closed".to_string())
}

impl LspClient {
    pub fn start(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        on_notify: impl Fn(String, Value) + Send + 'static,
    ) -> LspClient {
        let pending: Pending = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, rx) = channel::<Vec<u8>>();
        let wa = alive.clone();
        std::thread::spawn(move || {
            let mut out = writer;
            for frame in rx {
                if out.write_all(&frame).and_then(|_| out.flush()).is_err() {
                    wa.store(false, Ordering::SeqCst);
                    break;
                }
            }
        });
        let writer: Writer = tx;
        let (w, p, a) = (writer.clone(), pending.clone(), alive.clone());
        std::thread::spawn(move || {
            let mut reader = reader;
            let mut decoder = Decoder::default();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for msg in decoder.push(&buf[..n]).into_iter().flatten() {
                    match classify(msg) {
                        Some(Incoming::Response { id, result }) => {
                            if let Some(tx) = lock(&p).remove(&id) {
                                let _ = tx.send(result);
                            }
                        }
                        Some(Incoming::Notification { method, params }) => on_notify(method, params),
                        Some(Incoming::Request { id, .. }) => {
                            // configuration / progress requests: an empty answer is valid for all we use.
                            let _ = send(&w, &json!({"jsonrpc": "2.0", "id": id, "result": null}));
                        }
                        None => {}
                    }
                }
            }
            let mut pending = lock(&p);
            a.store(false, Ordering::SeqCst);
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err("server closed".into()));
            }
            on_notify(CLOSED.into(), Value::Null);
        });
        LspClient { writer, pending, next_id: AtomicI64::new(1), alive }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn request(&self, method: &str, params: Value) -> Receiver<Result<Value, String>> {
        let (tx, rx) = channel();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        {
            // Checked under the same lock the reader drains with: no request is left unanswered.
            let mut pending = lock(&self.pending);
            if !self.is_alive() {
                let _ = tx.send(Err("server closed".into()));
                return rx;
            }
            pending.insert(id, tx);
        }
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(e) = send(&self.writer, &msg) {
            if let Some(tx) = lock(&self.pending).remove(&id) {
                let _ = tx.send(Err(e));
            }
        }
        rx
    }

    pub fn request_blocking(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.request(method, params).recv_timeout(timeout).map_err(|_| format!("timeout waiting for {method}"))?
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        if !self.is_alive() {
            return Err("server closed".into());
        }
        send(&self.writer, &json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }
}
