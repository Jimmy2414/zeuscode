//! Shared helpers for the zeus-agent integration tests: start the fake ACP agent
//! (`zeus-fake-acp`) with a scenario, wait for events and read its message log.
#![allow(dead_code)] // each test file uses a different subset

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;
use zeus_agent::types::{AgentEvent, SessionStart};
use zeus_agent::AgentHandle;

/// A fresh folder `<temp>/zeus-agent-tests/<pid>-<n>/` holding a cwd named `a b é`
/// (spaces and an accent) and the log file. Not removed: it is tiny and useful after a failure.
fn fresh_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join("zeus-agent-tests").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a b é")).unwrap();
    dir
}

/// The fake agent's `Command` for `scenario`, built like `setup::launch_command`
/// (cwd, piped stdio, no console window). Returns the command and its log path.
pub fn fake_command(scenario: &str) -> (Command, PathBuf) {
    let dir = fresh_dir();
    let log = dir.join("fake.log");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zeus-fake-acp"));
    cmd.current_dir(dir.join("a b é"))
        .env("FAKE_ACP_SCENARIO", scenario)
        .env("FAKE_ACP_LOG", &log)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    zeus_core::no_console_window(&mut cmd);
    (cmd, log)
}

/// Starts the fake agent with `scenario`. Returns the handle, its events and the log path.
pub fn start(scenario: &str) -> (AgentHandle, Receiver<AgentEvent>, PathBuf) {
    start_with(scenario, SessionStart::New)
}

/// Like [`start`], opening the session new or loaded.
pub fn start_with(scenario: &str, session: SessionStart) -> (AgentHandle, Receiver<AgentEvent>, PathBuf) {
    let (cmd, log) = fake_command(scenario);
    let (handle, rx) = AgentHandle::start(cmd, session).expect("start fake agent");
    (handle, rx, log)
}

/// Next event, or panic after `secs` seconds.
pub fn next(rx: &Receiver<AgentEvent>, secs: u64) -> AgentEvent {
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Ok(ev) => ev,
        Err(RecvTimeoutError::Timeout) => panic!("no event within {secs} s"),
        Err(RecvTimeoutError::Disconnected) => panic!("event channel closed"),
    }
}

/// Waits for `Ready` (5 s), panicking on any other event first.
pub fn wait_ready(rx: &Receiver<AgentEvent>) {
    loop {
        match next(rx, 5) {
            AgentEvent::Ready => return,
            AgentEvent::SessionStarted(_) => {} // comes right before Ready
            other => panic!("expected Ready, got {other:?}"),
        }
    }
}

/// Collects events until `stop` returns true for one (included), within `secs` seconds overall.
pub fn collect_until(rx: &Receiver<AgentEvent>, secs: u64, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(ev) => {
                let done = stop(&ev);
                out.push(ev);
                if done {
                    return out;
                }
            }
            Err(e) => panic!("{e:?} after {out:?}"),
        }
    }
}

/// Every message the fake agent received, in order (one JSON per log line).
pub fn log_messages(log: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).expect("log line is JSON")).collect()
}

/// The `method` of each logged message (responses have none and are skipped).
pub fn log_methods(log: &Path) -> Vec<String> {
    log_messages(log).iter().filter_map(|m| m["method"].as_str().map(str::to_owned)).collect()
}

/// The first logged message with `method`.
pub fn logged(log: &Path, method: &str) -> Value {
    log_messages(log).into_iter().find(|m| m["method"] == method).unwrap_or_else(|| panic!("no {method} in log"))
}

/// Polls the log until `pred` holds (up to `secs` seconds); the fake logs asynchronously to our events.
pub fn wait_log(log: &Path, secs: u64, pred: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let msgs = log_messages(log);
        if pred(&msgs) {
            return msgs;
        }
        if Instant::now() >= deadline {
            panic!("log condition not met within {secs} s: {msgs:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
