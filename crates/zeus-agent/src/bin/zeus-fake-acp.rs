//! A scripted ACP agent for tests: newline-delimited JSON-RPC 2.0 over stdio, written by hand
//! (no `agent-client-protocol`) so it does not share code with the client under test.
//!
//! - `FAKE_ACP_SCENARIO`: what to do on `session/prompt` (see [`Scenario`]). Default `hello`.
//! - `FAKE_ACP_LOG`: every received line is appended there as it arrives (one JSON per line).
//! - `FAKE_ACP_EMBEDDED=0`: advertise `promptCapabilities.embeddedContext = false`.
//!
//! Session id is always `s1`. Tool call ids are `t1`; the permission request id is `perm-1`.

use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scenario {
    /// Chunks "Ho", "la", " Juan", then `end_turn`.
    Hello,
    /// Edit `tool_call` + `session/request_permission`; completed/failed by the answer; `end_turn`.
    Permission,
    /// Like `Permission`, plus a fourth option of a kind no ACP version has (`allow_for_session`,
    /// id `session`); answering `session` counts as allowed.
    PermissionUnknownKind,
    /// Execute `tool_call` that completes with text output, no permission; `end_turn`.
    Allowed,
    /// A chunk every 50 ms until `session/cancel`, then `cancelled`.
    Slow,
    /// Like `Permission` but only ends after `session/cancel` (and the permission answer): `cancelled`.
    SlowPermission,
    /// `session/new` fails with -32000 "Authentication required".
    Auth,
    /// One chunk, then exit code 3.
    Die,
    /// `session/prompt` fails like the adapter at the usage limit: -32603 "Internal error" with the
    /// human text in `data`.
    PromptError,
    /// 1 MB of stderr, an update for unknown tool `zz`, a `plan` update, an update of a kind no
    /// ACP version has (`zeus_unknown_kind`), then like `Hello`.
    Noisy,
    /// Like `Hello`; after `session/new` it also sends an `available_commands_update` (2 commands).
    Commands,
    /// `session/load` replays a user message "hola", an agent chunk "chau" and a completed edit
    /// tool call, then answers `{}`; prompts like `Hello`.
    Load,
    /// `session/load` fails with -32603, data "Session not found".
    LoadMissing,
    /// Like `Hello`; `session/new` answers a "model" config option (default, sonnet) and
    /// `session/set_config_option` changes it.
    Models,
}

impl Scenario {
    fn from_env() -> Scenario {
        match std::env::var("FAKE_ACP_SCENARIO").unwrap_or_default().as_str() {
            "permission" => Scenario::Permission,
            "permission_unknown_kind" => Scenario::PermissionUnknownKind,
            "allowed" => Scenario::Allowed,
            "slow" => Scenario::Slow,
            "slow_permission" => Scenario::SlowPermission,
            "auth" => Scenario::Auth,
            "die" => Scenario::Die,
            "noisy" => Scenario::Noisy,
            "commands" => Scenario::Commands,
            "load" => Scenario::Load,
            "load_missing" => Scenario::LoadMissing,
            "models" => Scenario::Models,
            "prompt_error" => Scenario::PromptError,
            "" | "hello" => Scenario::Hello,
            other => {
                eprintln!("zeus-fake-acp: unknown FAKE_ACP_SCENARIO {other:?}");
                std::process::exit(2);
            }
        }
    }
}

const SID: &str = "s1";
const TOOL_ID: &str = "t1";
const PERM_ID: &str = "perm-1";

fn send(msg: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{msg}");
    let _ = out.flush();
}

fn respond(id: &Value, result: Value) {
    send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn respond_error(id: &Value, code: i64, message: &str) {
    send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
}

fn respond_error_data(id: &Value, code: i64, message: &str, data: Value) {
    send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message, "data": data}}));
}

fn update(update: Value) {
    send(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": SID, "update": update}}));
}

fn models_option(current: &str) -> Value {
    json!([{"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": current,
            "options": [{"value": "default", "name": "Default (Opus)"}, {"value": "sonnet", "name": "Sonnet", "description": "Faster"}]}])
}

fn chunk(text: &str) {
    update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}));
}

/// Reads stdin lines on a thread: logs each one, then forwards the parsed JSON.
/// The channel closes on EOF.
fn reader() -> Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    let log = std::env::var_os("FAKE_ACP_LOG");
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(path) = &log {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(f, "{line}");
                }
            }
            match serde_json::from_str::<Value>(line) {
                Ok(v) => {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
                Err(_) => continue,
            }
        }
    });
    rx
}

fn is_cancel(msg: &Value) -> bool {
    msg["method"] == "session/cancel"
}

fn is_perm_answer(msg: &Value) -> bool {
    msg.get("method").is_none() && msg["id"] == PERM_ID
}

fn a_txt() -> String {
    std::env::current_dir().unwrap_or_default().join("a.txt").to_string_lossy().replace('\\', "/")
}

/// The adapter's shape for an Edit: `tool_call` (pending, diff) and then `session/request_permission`.
fn edit_tool_call_and_ask(extra_option: bool) {
    let path = a_txt();
    let diff = json!([{"type": "diff", "path": path, "oldText": "uno\n", "newText": "dos\n"}]);
    let raw = json!({"file_path": path, "old_string": "uno\n", "new_string": "dos\n"});
    let mut options = vec![
        json!({"kind": "allow_always", "name": "Always Allow", "optionId": "allow_always"}),
        json!({"kind": "allow_once", "name": "Allow", "optionId": "allow"}),
        json!({"kind": "reject_once", "name": "Reject", "optionId": "reject"}),
    ];
    if extra_option {
        options.push(json!({"kind": "allow_for_session", "name": "Allow for session", "optionId": "session"}));
    }
    update(json!({
        "_meta": {"claudeCode": {"toolName": "Edit"}},
        "sessionUpdate": "tool_call", "toolCallId": TOOL_ID, "rawInput": raw, "status": "pending",
        "title": "Edit a.txt", "kind": "edit", "content": diff, "locations": [{"path": path}],
    }));
    send(&json!({
        "jsonrpc": "2.0", "id": PERM_ID, "method": "session/request_permission",
        "params": {
            "sessionId": SID,
            "toolCall": {"toolCallId": TOOL_ID, "rawInput": raw, "title": "Edit a.txt", "kind": "edit",
                         "content": diff, "locations": [{"path": path}]},
            "options": options,
        },
    }));
}

/// True if the permission answer selected an allow option.
fn allowed(answer: &Value) -> bool {
    let outcome = &answer["result"]["outcome"];
    outcome["outcome"] == "selected" && matches!(outcome["optionId"].as_str(), Some("allow" | "allow_always" | "session"))
}

fn tool_status(status: &str) {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": TOOL_ID, "status": status}));
}

/// Runs one prompt turn. Returns the stop reason, or `None` if stdin closed.
fn prompt(scenario: Scenario, rx: &Receiver<Value>) -> Option<&'static str> {
    match scenario {
        Scenario::Hello | Scenario::Auth | Scenario::PromptError | Scenario::Commands | Scenario::Load | Scenario::LoadMissing | Scenario::Models => {}
        Scenario::Noisy => {
            let mut err = std::io::stderr().lock();
            let line = [b'x'; 1023];
            for _ in 0..1024 {
                let _ = err.write_all(&line);
                let _ = err.write_all(b"\n");
            }
            let _ = err.flush();
            drop(err);
            update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "zz", "status": "completed"}));
            update(json!({"sessionUpdate": "plan", "entries": [
                {"content": "Mirar", "priority": "medium", "status": "pending"}]}));
            update(json!({"sessionUpdate": "zeus_unknown_kind", "foo": 1}));
        }
        Scenario::Permission | Scenario::PermissionUnknownKind => {
            edit_tool_call_and_ask(scenario == Scenario::PermissionUnknownKind);
            let mut cancelled = false;
            loop {
                let msg = rx.recv().ok()?;
                if is_cancel(&msg) {
                    cancelled = true;
                } else if is_perm_answer(&msg) {
                    tool_status(if allowed(&msg) { "completed" } else { "failed" });
                    return Some(if cancelled { "cancelled" } else { "end_turn" });
                }
            }
        }
        Scenario::SlowPermission => {
            edit_tool_call_and_ask(false);
            let (mut cancelled, mut answered) = (false, false);
            while !(cancelled && answered) {
                let msg = rx.recv().ok()?;
                if is_cancel(&msg) {
                    cancelled = true;
                } else if is_perm_answer(&msg) {
                    answered = true;
                    tool_status(if allowed(&msg) { "completed" } else { "failed" });
                }
            }
            return Some("cancelled");
        }
        Scenario::Allowed => {
            update(json!({
                "_meta": {"claudeCode": {"toolName": "Bash"}},
                "sessionUpdate": "tool_call", "toolCallId": TOOL_ID, "status": "pending",
                "title": "`python x.py`", "kind": "execute",
                "rawInput": {"command": "python x.py", "description": "Run x.py"}, "content": [],
            }));
            update(json!({
                "sessionUpdate": "tool_call_update", "toolCallId": TOOL_ID, "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": "hola desde x.py\n"}}],
            }));
            return Some("end_turn");
        }
        Scenario::Slow => loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(msg) if is_cancel(&msg) => return Some("cancelled"),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => chunk("."),
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        },
        Scenario::Die => {
            chunk("Ho");
            std::process::exit(3);
        }
    }
    chunk("Ho");
    chunk("la");
    chunk(" Juan");
    Some("end_turn")
}

fn main() {
    let scenario = Scenario::from_env();
    let embedded = std::env::var("FAKE_ACP_EMBEDDED").map(|v| v != "0").unwrap_or(true);
    let rx = reader();
    while let Ok(msg) = rx.recv() {
        let Some(method) = msg["method"].as_str() else { continue }; // stray response
        let id = msg.get("id").cloned();
        match (method, id) {
            ("initialize", Some(id)) => respond(
                &id,
                json!({"protocolVersion": 1,
                       "agentCapabilities": {"promptCapabilities": {"embeddedContext": embedded}},
                       "authMethods": []}),
            ),
            ("session/new", Some(id)) if scenario == Scenario::Auth => {
                respond_error(&id, -32000, "Authentication required")
            }
            ("session/new", Some(id)) if scenario == Scenario::Models => respond(&id, json!({"sessionId": SID, "configOptions": models_option("default")})),
            ("session/set_config_option", Some(id)) => {
                let v = msg["params"]["value"].as_str().unwrap_or("default").to_string();
                respond(&id, json!({"configOptions": models_option(&v)}))
            }
            ("session/new", Some(id)) => {
                respond(
                    &id,
                    json!({"sessionId": SID, "modes": {"currentModeId": "default", "availableModes": [
                        {"id": "default", "name": "Default"},
                        {"id": "acceptEdits", "name": "Accept Edits"},
                        {"id": "plan", "name": "Plan Mode"},
                    ]}}),
                );
                if scenario == Scenario::Commands {
                    update(json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                        {"name": "compact", "description": "Compact the conversation"},
                        {"name": "review", "description": "Review code", "input": {"hint": "files"}, "zeus_extra": 1},
                    ]}));
                }
            }
            ("session/load", Some(id)) if scenario == Scenario::LoadMissing => {
                respond_error_data(&id, -32603, "Internal error", json!("Session not found"))
            }
            ("session/load", Some(id)) => {
                update(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "hola"}}));
                chunk("chau");
                update(json!({"sessionUpdate": "tool_call", "toolCallId": TOOL_ID, "title": "Edit a.txt", "kind": "edit",
                              "status": "completed",
                              "content": [{"type": "diff", "path": "C:/x/a.txt", "oldText": "a\n", "newText": "b\n"}]}));
                respond(&id, json!({}));
            }
            ("session/set_mode", Some(id)) => respond(&id, json!({})),
            ("session/prompt", Some(id)) if scenario == Scenario::PromptError => respond_error_data(
                &id,
                -32603,
                "Internal error",
                json!("You've hit your limit \u{00b7} resets 1:30am"),
            ),
            ("session/prompt", Some(id)) => match prompt(scenario, &rx) {
                Some(stop) => respond(&id, json!({"stopReason": stop})),
                None => return,
            },
            (_, Some(id)) => respond_error(&id, -32601, "Method not found"),
            (_, None) => {} // notifications such as a late session/cancel
        }
    }
}
