//! Tool calls, permission requests (with diff) and cancel, against the fake ACP agent.
mod common;

use std::path::Path;
use std::sync::mpsc::Receiver;

use common::{collect_until, log_methods, start, wait_log, wait_ready};
use serde_json::{json, Value};
use zeus_agent::types::{
    AgentEvent, PermKind, PermOption, PermissionAnswer, PermissionReply, StopReason, ToolInfo, ToolKind, ToolStatus,
};

fn prompt(handle: &zeus_agent::AgentHandle) {
    handle.prompt(vec![zeus_agent::types::PromptPart::Text("hola".into())]);
}

/// Events until the `Permission` one (5 s); returns its parts and what came before.
fn wait_permission(rx: &Receiver<AgentEvent>) -> (ToolInfo, Vec<PermOption>, PermissionReply, Vec<AgentEvent>) {
    let mut evs = collect_until(rx, 5, |e| matches!(e, AgentEvent::Permission { .. }));
    match evs.pop() {
        Some(AgentEvent::Permission { tool, options, reply }) => (tool, options, reply, evs),
        other => panic!("expected Permission, got {other:?}"),
    }
}

fn option_id(options: &[PermOption], kind: PermKind) -> String {
    options.iter().find(|o| o.kind == kind).unwrap_or_else(|| panic!("no {kind:?} in {options:?}")).id.clone()
}

/// Waits for the client's answer to the fake's permission request `perm-1` and returns its `result`.
fn perm_answer(log: &Path) -> Value {
    let is_answer = |m: &Value| m.get("method").is_none() && m["id"] == "perm-1";
    let msgs = wait_log(log, 5, |msgs| msgs.iter().any(is_answer));
    msgs.into_iter().find(is_answer).unwrap()["result"].clone()
}

fn turn_end(rx: &Receiver<AgentEvent>) -> Vec<AgentEvent> {
    collect_until(rx, 5, |e| matches!(e, AgentEvent::TurnEnded(_)))
}

fn tool_statuses(evs: &[AgentEvent]) -> Vec<Option<ToolStatus>> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::ToolUpdate(u) => Some(u.status),
            _ => None,
        })
        .collect()
}

fn ended_with(evs: &[AgentEvent], want: StopReason) {
    match evs.last() {
        Some(AgentEvent::TurnEnded(r)) => assert_eq!(*r, want, "{evs:?}"),
        other => panic!("expected TurnEnded, got {other:?}"),
    }
}

#[test]
fn permission_carries_diff() {
    let (handle, rx, _log) = start("permission");
    wait_ready(&rx);
    prompt(&handle);
    let (tool, options, reply, before) = wait_permission(&rx);
    assert_eq!(tool.id, "t1");
    assert_eq!(tool.title, "Edit a.txt");
    assert_eq!(tool.kind, ToolKind::Edit);
    assert_eq!(tool.diffs.len(), 1, "{tool:?}");
    assert!(tool.diffs[0].path.ends_with("a.txt"), "{tool:?}");
    assert_eq!(tool.diffs[0].old_text.as_deref(), Some("uno\n"));
    assert_eq!(tool.diffs[0].new_text, "dos\n");
    let kinds: Vec<PermKind> = options.iter().map(|o| o.kind).collect();
    assert_eq!(kinds, [PermKind::AllowAlways, PermKind::AllowOnce, PermKind::RejectOnce]);
    assert_eq!(options[1].id, "allow");
    assert_eq!(options[1].name, "Allow");
    // The pending tool_call came first, as a ToolCall with the same diff.
    let call = before.iter().find_map(|e| match e {
        AgentEvent::ToolCall(info) => Some(info),
        _ => None,
    });
    let call = call.unwrap_or_else(|| panic!("no ToolCall before Permission: {before:?}"));
    assert_eq!(call.kind, ToolKind::Edit);
    assert_eq!(call.status, ToolStatus::Pending);
    assert_eq!(call.diffs, tool.diffs);
    reply.answer(PermissionAnswer::Cancelled);
    handle.shutdown();
}

#[test]
fn accepted_permission_selects_allow_once() {
    let (handle, rx, log) = start("permission");
    wait_ready(&rx);
    prompt(&handle);
    let (_tool, options, reply, _) = wait_permission(&rx);
    let id = option_id(&options, PermKind::AllowOnce);
    reply.answer(PermissionAnswer::Selected(id.clone()));
    assert_eq!(perm_answer(&log), json!({"outcome": {"outcome": "selected", "optionId": id}}));
    let evs = turn_end(&rx);
    assert_eq!(tool_statuses(&evs), [Some(ToolStatus::Completed)], "{evs:?}");
    ended_with(&evs, StopReason::EndTurn);
    handle.shutdown();
}

#[test]
fn rejected_permission_selects_reject() {
    let (handle, rx, log) = start("permission");
    wait_ready(&rx);
    prompt(&handle);
    let (_tool, options, reply, _) = wait_permission(&rx);
    let id = option_id(&options, PermKind::RejectOnce);
    reply.answer(PermissionAnswer::Selected(id.clone()));
    assert_eq!(perm_answer(&log), json!({"outcome": {"outcome": "selected", "optionId": id}}));
    let evs = turn_end(&rx);
    assert_eq!(tool_statuses(&evs), [Some(ToolStatus::Failed)], "{evs:?}");
    ended_with(&evs, StopReason::EndTurn);
    handle.shutdown();
}

#[test]
fn dropped_reply_answers_cancelled() {
    let (handle, rx, log) = start("permission");
    wait_ready(&rx);
    prompt(&handle);
    let (_tool, _options, reply, _) = wait_permission(&rx);
    drop(reply);
    assert_eq!(perm_answer(&log), json!({"outcome": {"outcome": "cancelled"}}));
    let evs = turn_end(&rx);
    assert_eq!(tool_statuses(&evs), [Some(ToolStatus::Failed)], "{evs:?}");
    handle.shutdown();
}

#[test]
fn tool_without_permission_arrives_as_toolcall() {
    let (handle, rx, _log) = start("allowed");
    wait_ready(&rx);
    prompt(&handle);
    let evs = turn_end(&rx);
    assert!(!evs.iter().any(|e| matches!(e, AgentEvent::Permission { .. })), "{evs:?}");
    let call = evs.iter().find_map(|e| match e {
        AgentEvent::ToolCall(info) => Some(info),
        _ => None,
    });
    let call = call.unwrap_or_else(|| panic!("no ToolCall: {evs:?}"));
    assert_eq!(call.id, "t1");
    assert_eq!(call.kind, ToolKind::Execute);
    assert_eq!(call.status, ToolStatus::Pending);
    assert_eq!(call.detail, "python x.py");
    let update = evs.iter().find_map(|e| match e {
        AgentEvent::ToolUpdate(u) => Some(u),
        _ => None,
    });
    let update = update.unwrap_or_else(|| panic!("no ToolUpdate: {evs:?}"));
    assert_eq!(update.id, "t1");
    assert_eq!(update.status, Some(ToolStatus::Completed));
    assert_eq!(update.detail.as_deref(), Some("hola desde x.py\n"));
    ended_with(&evs, StopReason::EndTurn);
    handle.shutdown();
}

#[test]
fn cancel_sends_session_cancel() {
    let (handle, rx, log) = start("slow");
    wait_ready(&rx);
    prompt(&handle);
    collect_until(&rx, 5, |e| matches!(e, AgentEvent::Text(_)));
    handle.cancel();
    let evs = turn_end(&rx);
    ended_with(&evs, StopReason::Cancelled);
    assert!(log_methods(&log).iter().any(|m| m == "session/cancel"), "{:?}", log_methods(&log));
    handle.shutdown();
}

#[test]
fn cancel_answers_pending_permission_cancelled() {
    let (handle, rx, log) = start("slow_permission");
    wait_ready(&rx);
    prompt(&handle);
    let (_tool, _options, reply, _) = wait_permission(&rx);
    handle.cancel(); // the reply stays unanswered (held below)
    assert_eq!(perm_answer(&log), json!({"outcome": {"outcome": "cancelled"}}));
    let evs = turn_end(&rx);
    ended_with(&evs, StopReason::Cancelled);
    assert!(log_methods(&log).iter().any(|m| m == "session/cancel"), "{:?}", log_methods(&log));
    drop(reply);
    handle.shutdown();
}

#[test]
fn unknown_updates_are_ignored() {
    let (handle, rx, _log) = start("noisy");
    wait_ready(&rx);
    prompt(&handle);
    let evs = turn_end(&rx);
    let texts: Vec<&str> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["Ho", "la", " Juan"], "{evs:?}");
    let zz = evs.iter().find_map(|e| match e {
        AgentEvent::ToolUpdate(u) if u.id == "zz" => Some(u),
        _ => None,
    });
    let zz = zz.unwrap_or_else(|| panic!("no zz ToolUpdate: {evs:?}"));
    assert_eq!(zz.status, Some(ToolStatus::Completed));
    ended_with(&evs, StopReason::EndTurn);
    handle.shutdown();
}

/// A permission option of a kind ZeusCode does not know must never reach the UI (it would be
/// shown as, or chosen in place of, another kind), and it must not kill the session.
#[test]
fn unknown_option_kind_never_reaches_the_ui() {
    let (handle, rx, log) = start("permission_unknown_kind");
    wait_ready(&rx);
    prompt(&handle);
    let mut evs = collect_until(&rx, 5, |e| matches!(e, AgentEvent::Permission { .. } | AgentEvent::TurnEnded(_)));
    match evs.pop() {
        Some(AgentEvent::Permission { options, reply, .. }) => {
            assert!(!options.iter().any(|o| o.id == "session"), "{options:?}");
            let kinds: Vec<PermKind> = options.iter().map(|o| o.kind).collect();
            assert_eq!(kinds, [PermKind::AllowAlways, PermKind::AllowOnce, PermKind::RejectOnce]);
            let id = option_id(&options, PermKind::RejectOnce);
            reply.answer(PermissionAnswer::Selected(id.clone()));
            assert_eq!(perm_answer(&log), json!({"outcome": {"outcome": "selected", "optionId": id}}));
            let evs = turn_end(&rx);
            assert_eq!(tool_statuses(&evs), [Some(ToolStatus::Failed)], "{evs:?}");
            ended_with(&evs, StopReason::EndTurn);
        }
        // The crate may refuse the whole request (unknown enum value): then it answers with an
        // error, the fake fails the tool, and the turn still ends normally.
        Some(AgentEvent::TurnEnded(r)) => {
            assert_eq!(r, StopReason::EndTurn, "{evs:?}");
            let answer = perm_answer(&log);
            assert_ne!(answer["outcome"]["optionId"], "session", "{answer}");
        }
        other => panic!("unexpected {other:?} after {evs:?}"),
    }
    handle.shutdown();
}
