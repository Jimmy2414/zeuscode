//! Login needed, agent crash, clean shutdown and dropping the handle, against the fake ACP agent.
mod common;

use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use common::{collect_until, log_methods, next, start, wait_log, wait_ready};
use serde_json::json;
use zeus_agent::types::{AgentEvent, PromptPart, StopReason};
use zeus_agent::AgentHandle;

fn prompt(handle: &AgentHandle) {
    handle.prompt(vec![PromptPart::Text("hola".into())]);
}

/// True while `tasklist` still lists `pid`.
fn pid_alive(pid: u32) -> bool {
    let mut cmd = Command::new("tasklist");
    cmd.args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]);
    zeus_core::no_console_window(&mut cmd);
    let out = cmd.output().expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

/// Polls until `pid` is gone, up to `secs` seconds.
fn wait_gone(pid: u32, secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    !pid_alive(pid)
}

/// Waits until the event channel closes (the client thread ended), collecting what came before.
fn wait_closed(rx: &Receiver<AgentEvent>, secs: u64) -> Vec<AgentEvent> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(ev) => out.push(ev),
            Err(RecvTimeoutError::Disconnected) => return out,
            Err(RecvTimeoutError::Timeout) => panic!("client thread still running after {secs} s: {out:?}"),
        }
    }
}

#[test]
fn auth_required_gives_needs_login() {
    let (handle, rx, _log) = start("auth");
    match next(&rx, 5) {
        AgentEvent::NeedsLogin => {}
        other => panic!("expected NeedsLogin, got {other:?}"),
    }
    // Exactly NeedsLogin: the thread ends with nothing else (no Ready, no Died).
    let rest = wait_closed(&rx, 5);
    assert!(rest.is_empty(), "events after NeedsLogin: {rest:?}");
    assert!(wait_gone(handle.pid(), 3), "agent still running after NeedsLogin");
    handle.shutdown();
}

#[test]
fn agent_exit_gives_died() {
    let (handle, rx, _log) = start("die");
    wait_ready(&rx);
    prompt(&handle);
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Died(_)));
    let got: Vec<String> = evs.iter().map(|e| format!("{e:?}")).collect();
    assert_eq!(got, [r#"Text("Ho")"#, r#"Died("3")"#], "Text, then Died naming exit code 3");
    handle.shutdown();
}

/// Carried issue 1: an agent that dies while idle (clean EOF, no request pending) gives `Died`.
#[test]
fn idle_agent_exit_gives_died() {
    let (handle, rx, _log) = start("hello");
    wait_ready(&rx);
    zeus_core::kill_tree(handle.pid()); // taskkill /F → exit code 1
    match next(&rx, 5) {
        AgentEvent::Died(code) => assert_eq!(code, "1"),
        other => panic!("expected Died, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn shutdown_with_pending_permission_ends_process() {
    let (handle, rx, log) = start("slow_permission");
    wait_ready(&rx);
    prompt(&handle);
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Permission { .. }));
    let _reply = match evs.into_iter().last() {
        Some(AgentEvent::Permission { reply, .. }) => reply, // held: only shutdown may answer it
        other => panic!("expected Permission, got {other:?}"),
    };
    let pid = handle.pid();
    let t = Instant::now();
    handle.shutdown();
    assert!(t.elapsed() < Duration::from_secs(3), "shutdown took {:?}", t.elapsed());
    assert!(!pid_alive(pid), "agent pid {pid} still running after shutdown");
    // The fake logs every line it read before it was killed: shutdown flushed both.
    wait_log(&log, 2, |msgs| msgs.iter().any(|m| m["id"] == "perm-1"));
    let answer = common::log_messages(&log).into_iter().find(|m| m["id"] == "perm-1").expect("permission answer");
    assert_eq!(answer["result"], json!({"outcome": {"outcome": "cancelled"}}));
    assert!(log_methods(&log).iter().any(|m| m == "session/cancel"), "no session/cancel in log");
}

#[test]
fn noisy_stderr_does_not_block() {
    let (handle, rx, _log) = start("noisy");
    wait_ready(&rx);
    prompt(&handle);
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::TurnEnded(_)));
    match evs.last() {
        Some(AgentEvent::TurnEnded(r)) => assert_eq!(*r, StopReason::EndTurn),
        other => panic!("expected TurnEnded, got {other:?}"),
    }
    handle.shutdown();
}

/// Carried issues 3 and 4: dropping the handle while the handshake hangs ends the thread and the process.
#[test]
fn drop_during_hung_handshake_ends_thread_and_process() {
    // `findstr` reads stdin forever and never answers `initialize`.
    let mut cmd = Command::new("findstr");
    cmd.arg("zeus_never_matches")
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    zeus_core::no_console_window(&mut cmd);
    let (handle, rx) = AgentHandle::start(cmd, zeus_agent::types::SessionStart::New).expect("start findstr");
    let pid = handle.pid();
    assert!(matches!(rx.recv_timeout(Duration::from_millis(300)), Err(RecvTimeoutError::Timeout)));
    drop(handle);
    let evs = wait_closed(&rx, 3);
    assert!(evs.is_empty(), "events after drop: {evs:?}");
    assert!(wait_gone(pid, 3), "process {pid} still running after drop");
}

/// Carried issue 5: shutdown while idle emits nothing more (no spurious TurnEnded / Died).
#[test]
fn shutdown_emits_nothing_more() {
    let (handle, rx, _log) = start("hello");
    wait_ready(&rx);
    let pid = handle.pid();
    handle.shutdown();
    let evs = wait_closed(&rx, 3);
    assert!(evs.is_empty(), "events after shutdown: {evs:?}");
    assert!(!pid_alive(pid));
}

/// Final review I1: the adapter's usage-limit error carries the human text in `data`
/// ("Internal error" alone says nothing): the turn ends with that text.
#[test]
fn prompt_error_keeps_the_data_text() {
    let (handle, rx, _log) = start("prompt_error");
    wait_ready(&rx);
    prompt(&handle);
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::TurnEnded(_)));
    match evs.last() {
        Some(AgentEvent::TurnEnded(StopReason::Other(s))) => assert!(s.contains("hit your limit"), "{s:?}"),
        other => panic!("expected TurnEnded(Other), got {other:?}"),
    }
    handle.shutdown();
}
