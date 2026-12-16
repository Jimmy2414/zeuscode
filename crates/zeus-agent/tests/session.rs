//! Session start and live text, against the fake ACP agent.
mod common;

use common::{collect_until, log_methods, logged, start, start_with, wait_ready};
use zeus_agent::types::{AgentEvent, PromptPart, SessionStart, StopReason};

#[test]
fn initialize_advertises_terminal_auth_without_fs() {
    let (handle, rx, log) = start("hello");
    wait_ready(&rx);
    let caps = &logged(&log, "initialize")["params"]["clientCapabilities"];
    assert_eq!(caps["fs"]["readTextFile"], false, "{caps}");
    assert_eq!(caps["fs"]["writeTextFile"], false, "{caps}");
    assert_eq!(caps["terminal"], false, "{caps}");
    assert_eq!(caps["_meta"]["terminal-auth"], true, "{caps}");
    handle.shutdown();
}

#[test]
fn sets_default_mode_after_new_session() {
    let (handle, rx, log) = start("hello");
    wait_ready(&rx);
    let methods = log_methods(&log);
    assert!(methods.len() >= 3, "{methods:?}");
    assert_eq!(methods[..3], ["initialize", "session/new", "session/set_mode"], "{methods:?}");
    let set_mode = logged(&log, "session/set_mode");
    assert_eq!(set_mode["params"]["modeId"], "default");
    assert_eq!(set_mode["params"]["sessionId"], "s1");
    let new = logged(&log, "session/new");
    assert!(new["params"]["_meta"]["claudeCode"]["options"]["settingSources"].is_null(), "{new}");
    assert_eq!(new["params"]["mcpServers"], serde_json::json!([]), "{new}");
    let cwd = new["params"]["cwd"].as_str().unwrap();
    assert!(cwd.ends_with("a b é"), "{cwd}");
    handle.shutdown();
}

#[test]
fn streams_text_in_order() {
    let (handle, rx, _log) = start("hello");
    wait_ready(&rx);
    handle.prompt(vec![PromptPart::Text("hola".into())]);
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::TurnEnded(_)));
    let got: Vec<String> = evs.iter().map(|e| format!("{e:?}")).collect();
    let want: Vec<String> = [
        AgentEvent::Text("Ho".into()),
        AgentEvent::Text("la".into()),
        AgentEvent::Text(" Juan".into()),
        AgentEvent::TurnEnded(StopReason::EndTurn),
    ]
    .iter()
    .map(|e| format!("{e:?}"))
    .collect();
    assert_eq!(got, want);
    handle.shutdown();
}

#[test]
fn prompt_sends_blocks_in_order() {
    let (handle, rx, log) = start("hello");
    wait_ready(&rx);
    handle.prompt(vec![
        PromptPart::Text("mirá".into()),
        PromptPart::File { path: "C:\\proj\\x.ts".into(), unsaved_text: Some("let a = 1;".into()) },
    ]);
    collect_until(&rx, 5, |e| matches!(e, AgentEvent::TurnEnded(_)));
    let msgs = common::wait_log(&log, 5, |m| m.iter().any(|x| x["method"] == "session/prompt"));
    let prompt = msgs.iter().find(|m| m["method"] == "session/prompt").unwrap()["params"]["prompt"].clone();
    assert_eq!(prompt[0]["type"], "text", "{prompt}");
    assert_eq!(prompt[1]["type"], "resource", "{prompt}");
    assert_eq!(prompt[1]["resource"]["text"], "let a = 1;", "{prompt}");
    handle.shutdown();
}

#[test]
fn commands_arrive_as_event() {
    let (handle, rx, _log) = start("commands");
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Commands(_)));
    let Some(AgentEvent::Commands(cmds)) = evs.last() else { unreachable!() };
    assert_eq!(cmds.len(), 2, "{cmds:?}");
    assert_eq!((cmds[0].name.as_str(), cmds[0].description.as_str(), cmds[0].hint.as_deref()), ("compact", "Compact the conversation", None));
    assert_eq!((cmds[1].name.as_str(), cmds[1].hint.as_deref()), ("review", Some("files")));
    handle.shutdown();
}

// 2-B Task 1: a session new or loaded (history replayed before Ready).

#[test]
fn new_session_reports_its_id() {
    let (handle, rx, _log) = start("hello");
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Ready));
    let got: Vec<String> = evs.iter().map(|e| format!("{e:?}")).collect();
    assert_eq!(got, vec![format!("{:?}", AgentEvent::SessionStarted("s1".into())), format!("{:?}", AgentEvent::Ready)]);
    handle.shutdown();
}

#[test]
fn load_replays_then_ready() {
    let (handle, rx, log) = start_with("load", SessionStart::Load("old-1".into()));
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Ready));
    let kinds: Vec<&str> = evs
        .iter()
        .map(|e| match e {
            AgentEvent::UserText(t) if t == "hola" => "user",
            AgentEvent::Text(t) if t == "chau" => "text",
            AgentEvent::ToolCall(_) => "tool",
            AgentEvent::SessionStarted(id) if id == "old-1" => "started",
            AgentEvent::Ready => "ready",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["user", "text", "tool", "started", "ready"], "{evs:?}");
    let load = logged(&log, "session/load");
    assert_eq!(load["params"]["sessionId"], "old-1");
    assert_eq!(load["params"]["mcpServers"], serde_json::json!([]));
    assert!(log_methods(&log).iter().all(|m| m != "session/new"));
    handle.shutdown();
}

#[test]
fn load_missing_reports_load_failed() {
    let (handle, rx, _log) = start_with("load_missing", SessionStart::Load("gone".into()));
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::LoadFailed(_)));
    assert!(matches!(evs.last(), Some(AgentEvent::LoadFailed(m)) if m == "Session not found"), "{evs:?}");
    assert!(!evs.iter().any(|e| matches!(e, AgentEvent::Ready)));
    // Nothing after it: the process ends without Died.
    assert!(rx.recv_timeout(std::time::Duration::from_millis(800)).is_err());
    handle.shutdown();
}

// Model picker: the session's "model" option and set_config_option.

#[test]
fn models_arrive_and_can_be_switched() {
    let (handle, rx, log) = start("models");
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Ready));
    let first = evs.iter().find_map(|e| match e {
        AgentEvent::Models { current, options } => Some((current.clone(), options.clone())),
        _ => None,
    });
    let (current, options) = first.expect("models after session/new");
    assert_eq!(current, "default");
    assert_eq!(options.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["default", "sonnet"]);
    assert_eq!(options[1].name, "Sonnet");
    handle.set_model("sonnet");
    let evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Models { .. }));
    assert!(matches!(evs.last(), Some(AgentEvent::Models { current, .. }) if current == "sonnet"), "{evs:?}");
    let req = logged(&log, "session/set_config_option");
    assert_eq!(req["params"]["configId"], "model");
    assert_eq!(req["params"]["value"], "sonnet");
    handle.shutdown();
}

#[test]
fn set_mode_switches_claudes_session_mode() {
    let (handle, rx, log) = start("hello");
    wait_ready(&rx);
    handle.set_mode("plan");
    std::thread::sleep(std::time::Duration::from_millis(400));
    let modes: Vec<String> = common::log_messages(&log)
        .into_iter()
        .filter(|m| m["method"] == "session/set_mode")
        .map(|m| m["params"]["modeId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(modes, ["default", "plan"]);
    handle.shutdown();
}
