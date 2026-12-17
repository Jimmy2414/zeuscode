use std::path::PathBuf;
use zeus_agent::types::*;
use zeus_app::model::chat::*;

fn tool(id: &str, kind: ToolKind, status: ToolStatus) -> ToolInfo {
    ToolInfo { id: id.into(), title: id.into(), kind, status, detail: String::new(), diffs: vec![] }
}

fn upd(id: &str, status: ToolStatus) -> ToolUpdate {
    ToolUpdate { id: id.into(), title: None, status: Some(status), detail: None, diffs: vec![] }
}

fn perm(t: ToolInfo) -> AgentEvent {
    let (reply, _rx) = PermissionReply::new();
    AgentEvent::Permission { tool: t, options: vec![], reply }
}

fn tool_at(c: &Chat, i: usize) -> (&ToolInfo, bool) {
    match &c.items[i] {
        Item::Tool { info, auto_allowed, .. } => (info, *auto_allowed),
        other => panic!("not a tool: {other:?}"),
    }
}

#[test]
fn many_chunks_make_one_bubble() {
    let mut c = Chat::default();
    for _ in 0..5000 {
        c.apply(AgentEvent::Text("x".into()));
    }
    assert_eq!(c.items.len(), 1);
    match &c.items[0] {
        Item::Assistant(s) => assert_eq!(s.len(), 5000),
        other => panic!("{other:?}"),
    }
}

#[test]
fn empty_chunks_are_ignored() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Text(String::new()));
    c.apply(AgentEvent::Thought(String::new()));
    assert!(c.items.is_empty());
}

#[test]
fn text_after_tool_starts_new_bubble() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Text("a".into()));
    c.apply(AgentEvent::ToolCall(tool("t1", ToolKind::Read, ToolStatus::Pending)));
    c.apply(AgentEvent::Text("b".into()));
    assert_eq!(c.items.len(), 3);
    assert!(matches!(&c.items[2], Item::Assistant(s) if s == "b"));
}

#[test]
fn thought_merges_separately_from_text() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Thought("a".into()));
    c.apply(AgentEvent::Thought("b".into()));
    c.apply(AgentEvent::Text("c".into()));
    assert_eq!(c.items.len(), 2);
    assert!(matches!(&c.items[0], Item::Thought(s) if s == "ab"));
}

#[test]
fn update_for_unknown_tool_is_ignored() {
    let mut c = Chat::default();
    let a = c.apply(AgentEvent::ToolUpdate(upd("nope", ToolStatus::Completed)));
    assert!(c.items.is_empty());
    assert_eq!(a.completed_edit, None);
}

#[test]
fn update_replaces_detail_and_diffs() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Execute, ToolStatus::Pending)));
    let mut u = upd("t", ToolStatus::InProgress);
    u.detail = Some("ls".into());
    c.apply(AgentEvent::ToolUpdate(u));
    let mut u = upd("t", ToolStatus::InProgress);
    u.detail = Some("ls -l".into());
    c.apply(AgentEvent::ToolUpdate(u));
    assert_eq!(tool_at(&c, 0).0.detail, "ls -l");
}

#[test]
fn config_allowed_execute_is_marked() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Execute, ToolStatus::Pending)));
    c.apply(AgentEvent::ToolUpdate(upd("t", ToolStatus::Completed)));
    assert!(tool_at(&c, 0).1);
}

#[test]
fn asked_edit_is_not_marked() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.apply(AgentEvent::ToolUpdate(upd("t", ToolStatus::Completed)));
    assert!(!tool_at(&c, 0).1);
}

#[test]
fn read_is_never_marked() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Read, ToolStatus::Pending)));
    c.apply(AgentEvent::ToolUpdate(upd("t", ToolStatus::Completed)));
    assert!(!tool_at(&c, 0).1);
}

#[test]
fn permission_with_other_kind_keeps_earlier_kind() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    let a = c.apply(perm(tool("t", ToolKind::Other, ToolStatus::Pending)));
    assert_eq!(a.reply.as_ref().map(|r| r.0.as_str()), Some("t"));
    assert_eq!(tool_at(&c, 0).0.kind, ToolKind::Edit);
    assert_eq!(c.items.len(), 2);
    assert!(matches!(&c.items[1], Item::Permission(p) if p.tool_id == "t" && p.state == PermState::Waiting));
}

#[test]
fn permission_without_earlier_call_pushes_tool() {
    let mut c = Chat::default();
    c.apply(perm(tool("t", ToolKind::Execute, ToolStatus::Pending)));
    assert_eq!(c.items.len(), 2);
    assert!(matches!(&c.items[0], Item::Tool { .. }));
    assert!(matches!(&c.items[1], Item::Permission(_)));
}

#[test]
fn died_cancels_waiting_cards() {
    let mut c = Chat::default();
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.apply(AgentEvent::Died("boom".into()));
    assert!(c.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Cancelled)));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.died", m, _)) if m == "boom"));
    assert!(matches!(&c.phase, Phase::Dead(m) if m == "boom"));
}

#[test]
fn resolve_permission_sets_state() {
    let mut c = Chat::default();
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.resolve_permission("t", PermState::Accepted);
    assert!(c.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Accepted)));
}

#[test]
fn phases_follow_events() {
    let mut c = Chat::default();
    assert_eq!(c.phase, Phase::Connecting);
    c.apply(AgentEvent::Ready);
    assert_eq!(c.phase, Phase::Ready);
    c.user_sent("hola");
    assert_eq!(c.phase, Phase::Busy);
    assert!(matches!(&c.items[0], Item::User(s) if s == "hola"));
    c.apply(AgentEvent::TurnEnded(StopReason::EndTurn));
    assert_eq!(c.phase, Phase::Ready);
    c.apply(AgentEvent::NeedsLogin);
    assert_eq!(c.phase, Phase::NeedsLogin);
}

#[test]
fn completed_edit_reports_paths() {
    let mut c = Chat::default();
    let mut t = tool("e", ToolKind::Edit, ToolStatus::Pending);
    t.diffs = vec![FileDiff { path: PathBuf::from("a.txt"), old_text: None, new_text: "x".into() }];
    c.apply(AgentEvent::ToolCall(t));
    assert!(c.edited_paths("e").is_empty());
    let a = c.apply(AgentEvent::ToolUpdate(upd("e", ToolStatus::Completed)));
    assert_eq!(a.completed_edit, Some("e".to_string()));
    assert_eq!(c.edited_paths("e"), vec![PathBuf::from("a.txt")]);
}

#[test]
fn accept_action_depends_on_dirty_at_click() {
    assert_eq!(accept_action(true), AcceptAction::SaveThenAllow);
    assert_eq!(accept_action(false), AcceptAction::Allow);
}

#[test]
fn autoscroll_only_near_bottom() {
    assert!(should_autoscroll(10.));
    assert!(!should_autoscroll(200.));
}

// Final review I1: why a turn ended is shown, not swallowed.

fn busy_chat() -> Chat {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.user_sent("hola");
    c
}

#[test]
fn turn_end_turn_adds_no_notice() {
    let mut c = busy_chat();
    c.apply(AgentEvent::TurnEnded(StopReason::EndTurn));
    assert_eq!(c.phase, Phase::Ready);
    assert!(!c.items.iter().any(|i| matches!(i, Item::Notice(..))));
}

#[test]
fn turn_cancelled_adds_no_notice_and_cancels_cards() {
    let mut c = busy_chat();
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.apply(AgentEvent::TurnEnded(StopReason::Cancelled));
    assert_eq!(c.phase, Phase::Ready);
    assert!(!c.items.iter().any(|i| matches!(i, Item::Notice(..))));
    assert!(c.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Cancelled)));
}

#[test]
fn turn_max_tokens_shows_notice() {
    let mut c = busy_chat();
    c.apply(AgentEvent::TurnEnded(StopReason::MaxTokens));
    assert_eq!(c.phase, Phase::Ready);
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.turn_max_tokens", m, _)) if m.is_empty()));
}

#[test]
fn turn_refusal_shows_notice() {
    let mut c = busy_chat();
    c.apply(AgentEvent::TurnEnded(StopReason::Refusal));
    assert_eq!(c.phase, Phase::Ready);
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.turn_refused", m, _)) if m.is_empty()));
}

#[test]
fn turn_other_shows_the_reason() {
    let mut c = busy_chat();
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.apply(AgentEvent::TurnEnded(StopReason::Other("Something odd happened".into())));
    assert_eq!(c.phase, Phase::Ready);
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.turn_failed", m, _)) if m == "Something odd happened"));
    assert!(c.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Cancelled)));
}

// Final review I2: sending with no agent says so and offers Reiniciar chat (Dead).

#[test]
fn not_connected_shows_notice_and_dead() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.not_connected();
    assert!(matches!(c.phase, Phase::Dead(_)));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.not_connected", m, _)) if m.is_empty()));
    assert!(!c.items.iter().any(|i| matches!(i, Item::User(_))), "no User bubble for a message that was not sent");
}

// Final review I3: the agent thread ended without a final event.

#[test]
fn agent_gone_while_ready_becomes_dead() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.agent_gone("se terminó la conexión");
    assert!(matches!(&c.phase, Phase::Dead(m) if m == "se terminó la conexión"));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.died", m, _)) if m == "se terminó la conexión"));
}

#[test]
fn agent_gone_while_busy_cancels_cards() {
    let mut c = busy_chat();
    c.apply(perm(tool("t", ToolKind::Edit, ToolStatus::Pending)));
    c.agent_gone("x");
    assert!(matches!(c.phase, Phase::Dead(_)));
    assert!(c.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Cancelled)));
}

#[test]
fn agent_gone_keeps_needs_login() {
    let mut c = Chat::default();
    c.apply(AgentEvent::NeedsLogin);
    c.agent_gone("x");
    assert_eq!(c.phase, Phase::NeedsLogin);
    assert!(c.items.is_empty());
}

#[test]
fn agent_gone_keeps_dead() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Died("3".into()));
    c.agent_gone("x");
    assert!(matches!(&c.phase, Phase::Dead(m) if m == "3"));
    assert_eq!(c.items.len(), 1, "no second notice");
}

// Final review I4: the permission's tool is merged into the known one; no duplicate rows.

fn diff_a() -> Vec<FileDiff> {
    vec![FileDiff { path: PathBuf::from("a.txt"), old_text: Some("uno\n".into()), new_text: "dos\n".into() }]
}

fn tool_rows(c: &Chat) -> usize {
    c.items.iter().filter(|i| matches!(i, Item::Tool { .. })).count()
}

#[test]
fn permission_diffs_fill_a_tool_call_without_diffs() {
    let mut c = Chat::default();
    let mut early = tool("t", ToolKind::Edit, ToolStatus::Pending);
    early.title = String::new();
    c.apply(AgentEvent::ToolCall(early));
    let mut asked = tool("t", ToolKind::Edit, ToolStatus::Pending);
    asked.title = "Edit a.txt".into();
    asked.diffs = diff_a();
    c.apply(perm(asked));
    assert_eq!(tool_rows(&c), 1);
    assert_eq!(tool_at(&c, 0).0.diffs, diff_a());
    assert_eq!(tool_at(&c, 0).0.title, "Edit a.txt");
    let a = c.apply(AgentEvent::ToolUpdate(upd("t", ToolStatus::Completed)));
    assert_eq!(a.completed_edit, Some("t".to_string()));
    assert_eq!(c.edited_paths("t"), vec![PathBuf::from("a.txt")]);
}

#[test]
fn permission_with_empty_fields_keeps_known_ones() {
    let mut c = Chat::default();
    let mut early = tool("t", ToolKind::Edit, ToolStatus::Pending);
    early.diffs = diff_a();
    c.apply(AgentEvent::ToolCall(early));
    let mut asked = tool("t", ToolKind::Other, ToolStatus::Pending);
    asked.title = String::new();
    c.apply(perm(asked));
    let info = tool_at(&c, 0).0;
    assert_eq!(info.diffs, diff_a());
    assert_eq!(info.title, "t");
    assert_eq!(info.kind, ToolKind::Edit);
}

#[test]
fn tool_call_after_permission_is_one_row() {
    let mut c = Chat::default();
    let mut asked = tool("t", ToolKind::Edit, ToolStatus::Pending);
    asked.diffs = diff_a();
    c.apply(perm(asked));
    c.apply(AgentEvent::ToolCall(tool("t", ToolKind::Edit, ToolStatus::InProgress)));
    assert_eq!(tool_rows(&c), 1);
    assert_eq!(tool_at(&c, 0).0.status, ToolStatus::InProgress);
    assert_eq!(tool_at(&c, 0).0.diffs, diff_a(), "a ToolCall without diffs keeps the known ones");
}

#[test]
fn completed_is_reported_once() {
    let mut c = Chat::default();
    let mut t = tool("e", ToolKind::Edit, ToolStatus::Completed);
    t.diffs = diff_a();
    let a = c.apply(AgentEvent::ToolCall(t.clone()));
    assert_eq!(a.completed_edit, Some("e".to_string()));
    let a = c.apply(AgentEvent::ToolCall(t));
    assert_eq!(a.completed_edit, None);
    let a = c.apply(AgentEvent::ToolUpdate(upd("e", ToolStatus::Completed)));
    assert_eq!(a.completed_edit, None);
    assert_eq!(tool_rows(&c), 1);
}

// Plan 2A.1, Task 2: known errors bring their fix; the agent's `/` commands.

#[test]
fn limit_error_offers_update() {
    assert_eq!(classify_error("API Error: Rate limit reached"), Some(("ai.err_limit", FixAction::UpdateClaude)));
    assert_eq!(classify_error("You've hit your limit"), Some(("ai.err_limit", FixAction::UpdateClaude)));
}

#[test]
fn auth_wins_over_generic() {
    assert_eq!(classify_error("401 rate limit"), Some(("ai.err_auth", FixAction::Login)));
    assert_eq!(classify_error("Please run /login"), Some(("ai.err_auth", FixAction::Login)));
}

#[test]
fn model_not_found_offers_update() {
    assert_eq!(
        classify_error("not_found_error: model: claude-x does not exist"),
        Some(("ai.err_model", FixAction::UpdateClaude))
    );
    // "not found" without "model" is not a model error.
    assert_ne!(classify_error("file not found").map(|c| c.0), Some("ai.err_model"));
}

#[test]
fn network_offers_retry() {
    assert_eq!(classify_error("connect ECONNREFUSED 127.0.0.1"), Some(("ai.err_network", FixAction::Retry)));
    assert_eq!(classify_error("TypeError: fetch failed"), Some(("ai.err_network", FixAction::Retry)));
}

#[test]
fn adapter_error_offers_adapter_update() {
    assert_eq!(classify_error("Unknown method: session/foo"), Some(("ai.err_adapter", FixAction::UpdateAdapter)));
}

#[test]
fn unknown_error_has_no_action() {
    assert_eq!(classify_error("Something odd happened"), None);
}

#[test]
fn commands_event_replaces_list() {
    let mut c = Chat::default();
    let cmd = |n: &str| SlashCommand { name: n.into(), description: String::new(), hint: None };
    c.apply(AgentEvent::Commands(vec![cmd("a"), cmd("b")]));
    c.apply(AgentEvent::Commands(vec![cmd("review")]));
    assert_eq!(c.commands.len(), 1);
    assert_eq!(c.commands[0].name, "review");
}

#[test]
fn turn_failed_with_limit_has_action() {
    let mut c = busy_chat();
    c.apply(AgentEvent::TurnEnded(StopReason::Other("API Error: Rate limit reached".into())));
    assert!(matches!(
        c.items.last(),
        Some(Item::Notice("ai.err_limit", m, Some(FixAction::UpdateClaude))) if m == "API Error: Rate limit reached"
    ));
}

#[test]
fn died_with_network_error_has_retry() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.apply(AgentEvent::Died("fetch failed".into()));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.err_network", _, Some(FixAction::Retry)))));
}

#[test]
fn unknown_failure_keeps_generic_notice() {
    let mut c = busy_chat();
    c.apply(AgentEvent::TurnEnded(StopReason::Other("weird".into())));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.turn_failed", m, None)) if m == "weird"));
}

// 2-B Task 3: history replayed by session/load, and the state dot of a chat.

#[test]
fn replay_builds_history() {
    let mut c = Chat::default();
    c.begin_replay();
    c.apply(AgentEvent::UserText("ho".into()));
    c.apply(AgentEvent::UserText("la".into()));
    c.apply(AgentEvent::Text("chau".into()));
    c.apply(AgentEvent::ToolCall(tool("t1", ToolKind::Edit, ToolStatus::Completed)));
    c.apply(AgentEvent::Ready);
    c.end_replay();
    assert!(matches!(&c.items[0], Item::User(s) if s == "hola"), "{:?}", c.items);
    assert!(matches!(&c.items[1], Item::Assistant(s) if s == "chau"));
    assert!(matches!(&c.items[2], Item::Tool { .. }));
    assert_eq!(c.items.len(), 3);
    assert_eq!(c.phase, Phase::Ready);
}

#[test]
fn replay_has_no_side_effects() {
    let mut c = Chat::default();
    c.begin_replay();
    let a = c.apply(AgentEvent::ToolCall(tool("t1", ToolKind::Edit, ToolStatus::Pending)));
    assert!(a.completed_edit.is_none());
    let a = c.apply(AgentEvent::ToolUpdate(upd("t1", ToolStatus::Completed)));
    assert!(a.completed_edit.is_none(), "replayed edits must not reload tabs");
    let a = c.apply(AgentEvent::ToolCall(tool("t2", ToolKind::Execute, ToolStatus::Completed)));
    assert!(a.completed_edit.is_none());
    assert!(!tool_at(&c, 0).1, "no 'allowed by your settings' on replayed tools");
    assert!(!tool_at(&c, 1).1);
    assert_eq!(tool_at(&c, 0).0.status, ToolStatus::Completed);
}

#[test]
fn user_text_outside_replay_is_ignored() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.user_sent("hola");
    c.apply(AgentEvent::UserText("hola".into()));
    assert_eq!(c.items.len(), 1);
}

#[test]
fn waiting_permission_dot() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.user_sent("x");
    c.apply(perm(tool("t1", ToolKind::Edit, ToolStatus::Pending)));
    assert_eq!(c.dot(), ChatDot::NeedsYou);
}

#[test]
fn busy_dot() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    assert_eq!(c.dot(), ChatDot::Idle);
    c.user_sent("x");
    assert_eq!(c.dot(), ChatDot::Busy);
}

#[test]
fn done_until_seen() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.user_sent("x");
    c.apply(AgentEvent::TurnEnded(StopReason::EndTurn));
    assert_eq!(c.dot(), ChatDot::Done);
    c.mark_seen();
    assert_eq!(c.dot(), ChatDot::Idle);
}

#[test]
fn turn_ended_while_seen_is_idle() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.set_seen(true);
    c.user_sent("x");
    c.apply(AgentEvent::TurnEnded(StopReason::EndTurn));
    assert_eq!(c.dot(), ChatDot::Idle);
}

#[test]
fn dead_dot_is_error() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Died("1".into()));
    assert_eq!(c.dot(), ChatDot::Error);
}

#[test]
fn load_failed_shows_notice() {
    let mut c = Chat::default();
    c.begin_replay();
    c.apply(AgentEvent::LoadFailed("Session not found".into()));
    assert!(matches!(c.phase, Phase::Dead(_)));
    assert!(matches!(c.items.last(), Some(Item::Notice("ai.chat_load_failed", _, None))), "{:?}", c.items);
    assert!(!c.replaying());
}

#[test]
fn session_started_changes_nothing() {
    let mut c = Chat::default();
    c.apply(AgentEvent::SessionStarted("s1".into()));
    assert!(c.items.is_empty());
    assert_eq!(c.phase, Phase::Connecting);
}

// 2-B.2 Task 2: worktree hints from tools.

#[test]
fn enter_worktree_tool_flags_applied() {
    let mut c = Chat::default();
    c.apply(AgentEvent::ToolCall(ToolInfo { title: "EnterWorktree".into(), ..tool("w", ToolKind::Other, ToolStatus::Pending) }));
    let a = c.apply(AgentEvent::ToolUpdate(upd("w", ToolStatus::Completed)));
    assert!(a.entered_worktree);
    let mut r = Chat::default();
    r.begin_replay();
    let a = r.apply(AgentEvent::ToolCall(ToolInfo { title: "ExitWorktree".into(), ..tool("x", ToolKind::Other, ToolStatus::Completed) }));
    assert!(a.entered_worktree, "also while replaying");
    let a = r.apply(AgentEvent::ToolCall(tool("y", ToolKind::Read, ToolStatus::Completed)));
    assert!(!a.entered_worktree);
}

#[test]
fn worktree_hint_is_newest_path_in_a_copy() {
    let mut c = Chat::default();
    assert_eq!(c.worktree_hint(), None);
    let mut t = tool("e", ToolKind::Edit, ToolStatus::Completed);
    t.diffs = vec![FileDiff { path: PathBuf::from(r"C:\p\.claude\worktrees\w1\a.ts"), old_text: None, new_text: "x".into() }];
    c.apply(AgentEvent::ToolCall(t));
    let mut r = tool("r", ToolKind::Read, ToolStatus::Completed);
    r.detail = r"C:\p\src\b.ts".into();
    c.apply(AgentEvent::ToolCall(r));
    assert_eq!(c.worktree_hint(), Some(PathBuf::from(r"C:\p\.claude\worktrees\w1\a.ts")));
}

// 🤖 board: what a card shows.

#[test]
fn edited_files_counts_distinct_paths_of_done_edits() {
    let mut c = Chat::default();
    let mut a = tool("a", ToolKind::Edit, ToolStatus::Completed);
    a.diffs = vec![FileDiff { path: PathBuf::from("x.ts"), old_text: None, new_text: "1".into() }];
    let mut b = tool("b", ToolKind::Edit, ToolStatus::Completed);
    b.diffs = vec![FileDiff { path: PathBuf::from("x.ts"), old_text: None, new_text: "2".into() }, FileDiff { path: PathBuf::from("y.ts"), old_text: None, new_text: "3".into() }];
    let mut pending = tool("p", ToolKind::Edit, ToolStatus::Pending);
    pending.diffs = vec![FileDiff { path: PathBuf::from("z.ts"), old_text: None, new_text: "4".into() }];
    for t in [a, b, pending] {
        c.apply(AgentEvent::ToolCall(t));
    }
    assert_eq!(c.edited_files(), 2);
}

#[test]
fn waiting_card_names_the_tool() {
    let mut c = Chat::default();
    c.apply(AgentEvent::Ready);
    c.user_sent("x");
    assert_eq!(c.waiting_card(), None);
    c.apply(perm(tool("t9", ToolKind::Edit, ToolStatus::Pending)));
    assert_eq!(c.waiting_card(), Some(("t9".to_string(), "t9".to_string())));
}

// Context usage and the usage limit's reset time.

#[test]
fn context_percent_rounds() {
    assert_eq!(context_percent(84_000, 200_000), 42);
    assert_eq!(context_percent(0, 0), 0);
    assert_eq!(context_percent(250_000, 200_000), 100);
}

#[test]
fn reset_time_comes_from_the_limit_text() {
    assert_eq!(limit_reset("You've hit your limit · resets 1:30am"), Some("1:30am".to_string()));
    assert_eq!(limit_reset("Claude usage limit reached. Your limit resets at 5pm (America/Buenos_Aires)."), Some("5pm (America/Buenos_Aires)".to_string()));
    assert_eq!(limit_reset("Something else"), None);
}

#[test]
fn working_label_shows_time_and_tokens() {
    use zeus_app::model::chat::working_detail;
    assert_eq!(working_detail(5, None), "5s");
    assert_eq!(working_detail(74, None), "1m 14s");
    assert_eq!(working_detail(3725, None), "1h 2m");
    assert_eq!(working_detail(74, Some(0)), "1m 14s");
    assert_eq!(working_detail(74, Some(850)), "1m 14s · ↑ 850 tokens");
    assert_eq!(working_detail(74, Some(16_300)), "1m 14s · ↑ 16.3k tokens");
    assert_eq!(working_detail(74, Some(1_260_000)), "1m 14s · ↑ 1.3M tokens");
}

#[test]
fn activity_says_what_claude_is_doing_now() {
    let mut items = vec![Item::User("hola".into())];
    assert_eq!(activity(&items), Activity::Thinking);
    items.push(Item::Thought("veamos".into()));
    assert_eq!(activity(&items), Activity::Thinking);
    let mut t = tool("t1", ToolKind::Edit, ToolStatus::InProgress);
    t.title = "Edit app/page.tsx".into();
    items.push(Item::Tool { info: t.clone(), auto_allowed: false, open: false });
    assert_eq!(activity(&items), Activity::Tool("Edit app/page.tsx".into()));
    // A finished tool: Claude is back to thinking.
    t.status = ToolStatus::Completed;
    items[2] = Item::Tool { info: t, auto_allowed: false, open: false };
    assert_eq!(activity(&items), Activity::Thinking);
    items.push(Item::Assistant("Listo, cambié".into()));
    assert_eq!(activity(&items), Activity::Writing);
    // A card waiting for you wins over everything.
    items.push(Item::Permission(PermCard { tool_id: "t2".into(), options: Vec::new(), state: PermState::Waiting }));
    items.push(Item::Thought("…".into()));
    assert_eq!(activity(&items), Activity::NeedsYou);
}
