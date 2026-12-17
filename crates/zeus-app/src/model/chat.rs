//! Pure conversation model: folds `AgentEvent`s into chat items.
use std::collections::HashSet;
use std::path::PathBuf;
use zeus_agent::types::{
    AgentEvent, PermOption, PermissionReply, SlashCommand, StopReason, ToolInfo, ToolKind, ToolStatus,
};

/// What a notice's button does to fix the error it reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixAction {
    UpdateClaude,
    Login,
    Retry,
    UpdateAdapter,
    InstallClaude,
}

/// Turns a known error text into a notice key and its fix. The most specific match wins: auth,
/// then model, then usage limit, then network, then adapter. Unknown errors → None.
pub fn classify_error(text: &str) -> Option<(&'static str, FixAction)> {
    let t = text.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if any(&["authentication", "please run /login", "unauthorized", "401", "oauth"]) {
        Some(("ai.err_auth", FixAction::Login))
    } else if t.contains("model") && any(&["not found", "not_found_error", "does not exist", "invalid model"]) {
        Some(("ai.err_model", FixAction::UpdateClaude))
    } else if any(&["rate limit", "usage limit", "hit your limit", "429", "overloaded"]) {
        Some(("ai.err_limit", FixAction::UpdateClaude))
    } else if any(&["econnrefused", "network", "fetch failed", "etimedout", "enotfound"]) {
        Some(("ai.err_network", FixAction::Retry))
    } else if any(&["unsupported", "protocol", "unknown method"]) {
        Some(("ai.err_adapter", FixAction::UpdateAdapter))
    } else {
        None
    }
}

/// How full the context window is, 0–100.
pub fn context_percent(used: u64, size: u64) -> u8 {
    if size == 0 {
        return 0;
    }
    ((used.min(size) * 100 + size / 2) / size) as u8
}

/// When the usage limit resets, from the limit error ("… resets 1:30am", "… resets at 5pm (zona).").
pub fn limit_reset(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let i = lower.find("resets")?;
    let rest = text[i + "resets".len()..].trim_start();
    let rest = rest.strip_prefix("at ").unwrap_or(rest);
    let r = rest.trim().trim_end_matches('.').trim();
    (!r.is_empty()).then(|| r.to_string())
}

/// The notice for a failure: the classified one with its fix, or `fallback` without one.
fn failure_notice(fallback: &'static str, msg: String) -> Item {
    match classify_error(&msg) {
        Some((key, action)) => Item::Notice(key, msg, Some(action)),
        None => Item::Notice(fallback, msg, None),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermState {
    Waiting,
    Accepted,
    Rejected,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct PermCard {
    pub tool_id: String,
    pub options: Vec<PermOption>,
    pub state: PermState,
}

#[derive(Clone, Debug)]
pub enum Item {
    User(String),
    Assistant(String),
    Thought(String),
    Tool { info: ToolInfo, auto_allowed: bool, open: bool },
    Permission(PermCard),
    /// Locale key, its argument and an optional fix button.
    Notice(&'static str, String, Option<FixAction>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    Ready,
    Busy,
    NeedsLogin,
    Dead(String),
}

/// The dot next to a chat in the "💬 Chats" list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatDot {
    Idle,
    Busy,
    NeedsYou,
    /// A turn ended while the chat was not on screen.
    Done,
    Error,
}

#[derive(Debug)]
pub struct Chat {
    pub items: Vec<Item>,
    pub phase: Phase,
    /// The agent's `/` commands, as last sent.
    pub commands: Vec<SlashCommand>,
    asked: HashSet<String>,
    /// `session/load` is replaying the history: build rows, act on nothing.
    replaying: bool,
    /// The chat is on screen now.
    seen: bool,
    /// A turn ended while it was not on screen.
    unseen: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Chat {
            items: Vec::new(),
            phase: Phase::Connecting,
            commands: Vec::new(),
            asked: HashSet::new(),
            replaying: false,
            seen: false,
            unseen: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Applied {
    /// Id of an Edit/Delete/Move tool that just completed.
    pub completed_edit: Option<String>,
    /// Permission reply the caller must store, with its tool id.
    pub reply: Option<(String, PermissionReply)>,
    /// A Claude Code `EnterWorktree` / `ExitWorktree` tool just completed (also while replaying):
    /// the caller reads `git worktree list` again.
    pub entered_worktree: bool,
}

fn is_worktree_tool(title: &str) -> bool {
    let t = title.trim_start();
    t.starts_with("EnterWorktree") || t.starts_with("ExitWorktree")
}

fn in_copy(s: &str) -> bool {
    s.replace('/', "\\").to_lowercase().contains("\\.claude\\worktrees\\")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptAction {
    Allow,
    SaveThenAllow,
}

pub fn accept_action(target_dirty: bool) -> AcceptAction {
    if target_dirty {
        AcceptAction::SaveThenAllow
    } else {
        AcceptAction::Allow
    }
}

pub fn should_autoscroll(offset_from_bottom: f32) -> bool {
    offset_from_bottom < 24.0
}

fn is_edit(kind: ToolKind) -> bool {
    matches!(kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move)
}

/// Folds a newer description of a known tool into it: only non-empty title, detail and diffs, and a
/// kind other than `Other`, replace what is known. `status` is taken only from a `tool_call` (a
/// permission request's status is a default, not news).
fn merge_tool(info: &mut ToolInfo, new: ToolInfo, take_status: bool) {
    if !new.title.is_empty() {
        info.title = new.title;
    }
    if new.kind != ToolKind::Other {
        info.kind = new.kind;
    }
    if !new.detail.is_empty() {
        info.detail = new.detail;
    }
    if !new.diffs.is_empty() {
        info.diffs = new.diffs;
    }
    if take_status {
        info.status = new.status;
    }
}

impl Chat {
    /// `session/load` starts: what arrives until `end_replay` is history.
    pub fn begin_replay(&mut self) {
        self.phase = Phase::Connecting;
        self.replaying = true;
    }

    pub fn end_replay(&mut self) {
        self.replaying = false;
    }

    pub fn replaying(&self) -> bool {
        self.replaying
    }

    /// The dot of the chat list.
    pub fn dot(&self) -> ChatDot {
        let waiting = self.items.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Waiting));
        if matches!(self.phase, Phase::Dead(_)) {
            ChatDot::Error
        } else if waiting {
            ChatDot::NeedsYou
        } else if self.phase == Phase::Busy || (self.phase == Phase::Connecting && self.replaying) {
            ChatDot::Busy
        } else if self.unseen {
            ChatDot::Done
        } else {
            ChatDot::Idle
        }
    }

    /// The user is looking at it now: a finished turn is no longer news.
    pub fn mark_seen(&mut self) {
        self.unseen = false;
    }

    /// Whether the chat is the one on screen (`true` also clears the "listo" dot).
    pub fn set_seen(&mut self, seen: bool) {
        self.seen = seen;
        if seen {
            self.unseen = false;
        }
    }

    /// `session/load` failed: the conversation is no longer in Claude Code.
    pub fn load_failed(&mut self, why: &str) {
        self.replaying = false;
        self.phase = Phase::Dead(why.to_string());
        self.items.push(Item::Notice("ai.chat_load_failed", why.to_string(), None));
    }

    pub fn user_sent(&mut self, text: &str) {
        self.items.push(Item::User(text.to_string()));
        self.phase = Phase::Busy;
    }

    /// The user tried to send but there is no agent: say so and offer Reiniciar chat (`Dead`).
    /// The caller keeps the text in the box; no User bubble is added.
    pub fn not_connected(&mut self) {
        self.phase = Phase::Dead(String::new());
        self.cancel_waiting();
        self.items.push(Item::Notice("ai.not_connected", String::new(), None));
    }

    /// The agent's thread ended. If no final event (`Died`, `NeedsLogin`) said so, the chat ends
    /// here as `Died(why)`, so it is never left Ready or Busy without an agent.
    pub fn agent_gone(&mut self, why: &str) {
        if !matches!(self.phase, Phase::Dead(_) | Phase::NeedsLogin) {
            self.apply(AgentEvent::Died(why.to_string()));
        }
    }

    pub fn apply(&mut self, ev: AgentEvent) -> Applied {
        let mut out = Applied::default();
        match ev {
            AgentEvent::Ready => self.phase = Phase::Ready,
            AgentEvent::SessionStarted(_) | AgentEvent::Models { .. } | AgentEvent::Usage { .. } | AgentEvent::Steered(_) => {}
            AgentEvent::LoadFailed(why) => self.load_failed(&why),
            AgentEvent::UserText(t) => {
                // Outside a replay the bubble was already added by `user_sent`.
                if !self.replaying || t.is_empty() {
                    return out;
                }
                match self.items.last_mut() {
                    Some(Item::User(s)) => s.push_str(&t),
                    _ => self.items.push(Item::User(t)),
                }
            }
            AgentEvent::Text(t) => {
                if t.is_empty() {
                    return out;
                }
                match self.items.last_mut() {
                    Some(Item::Assistant(s)) => s.push_str(&t),
                    _ => self.items.push(Item::Assistant(t)),
                }
            }
            AgentEvent::Thought(t) => {
                if t.is_empty() {
                    return out;
                }
                match self.items.last_mut() {
                    Some(Item::Thought(s)) => s.push_str(&t),
                    _ => self.items.push(Item::Thought(t)),
                }
            }
            AgentEvent::ToolCall(new) => {
                let id = new.id.clone();
                // A known id (the permission came first, or a repeated tool_call) merges: one row.
                let was_done = match self.tool_mut(&id) {
                    Some((info, _)) => {
                        let was_done = info.status == ToolStatus::Completed;
                        merge_tool(info, new, true);
                        was_done
                    }
                    None => {
                        self.items.push(Item::Tool { info: new, auto_allowed: false, open: false });
                        false
                    }
                };
                let done = self.tool_mut(&id).is_some_and(|(info, _)| info.status == ToolStatus::Completed);
                if !was_done && done && self.tool_mut(&id).is_some_and(|(info, _)| is_worktree_tool(&info.title)) {
                    out.entered_worktree = true;
                }
                if !was_done && done && !self.replaying {
                    out.completed_edit = self.on_completed(&id);
                }
            }
            AgentEvent::ToolUpdate(u) => {
                let Some((info, _)) = self.tool_mut(&u.id) else { return out };
                let was_done = info.status == ToolStatus::Completed;
                if let Some(t) = u.title {
                    info.title = t;
                }
                if let Some(s) = u.status {
                    info.status = s;
                }
                if let Some(d) = u.detail {
                    info.detail = d;
                }
                if !u.diffs.is_empty() {
                    info.diffs = u.diffs;
                }
                let now_done = !was_done && info.status == ToolStatus::Completed;
                if now_done && is_worktree_tool(&info.title) {
                    out.entered_worktree = true;
                }
                if now_done && !self.replaying {
                    out.completed_edit = self.on_completed(&u.id);
                }
            }
            AgentEvent::Permission { tool, options, reply } => {
                let id = tool.id.clone();
                // The request's tool can carry the diff the earlier tool_call lacked: the card must show it.
                match self.tool_mut(&id) {
                    Some((info, _)) => merge_tool(info, tool, false),
                    None => self.items.push(Item::Tool { info: tool, auto_allowed: false, open: false }),
                }
                self.asked.insert(id.clone());
                self.items.push(Item::Permission(PermCard {
                    tool_id: id.clone(),
                    options,
                    state: PermState::Waiting,
                }));
                out.reply = Some((id, reply));
            }
            AgentEvent::TurnEnded(r) => {
                self.phase = Phase::Ready;
                if !self.seen {
                    self.unseen = true;
                }
                self.cancel_waiting();
                match r {
                    StopReason::EndTurn | StopReason::Cancelled => {}
                    StopReason::MaxTokens => self.items.push(Item::Notice("ai.turn_max_tokens", String::new(), None)),
                    StopReason::Refusal => self.items.push(Item::Notice("ai.turn_refused", String::new(), None)),
                    StopReason::Other(m) => self.items.push(failure_notice("ai.turn_failed", m)),
                }
            }
            AgentEvent::Commands(v) => self.commands = v,
            AgentEvent::NeedsLogin => self.phase = Phase::NeedsLogin,
            AgentEvent::Died(m) => {
                self.phase = Phase::Dead(m.clone());
                self.cancel_waiting();
                self.items.push(failure_notice("ai.died", m));
            }
        }
        out
    }

    fn tool_mut(&mut self, id: &str) -> Option<(&mut ToolInfo, &mut bool)> {
        self.items.iter_mut().find_map(|i| match i {
            Item::Tool { info, auto_allowed, .. } if info.id == id => Some((info, auto_allowed)),
            _ => None,
        })
    }

    /// Marks config-allowed tools; returns the id when an edit completed.
    fn on_completed(&mut self, id: &str) -> Option<String> {
        let asked = self.asked.contains(id);
        let (info, auto) = self.tool_mut(id)?;
        let kind = info.kind;
        if !asked && (is_edit(kind) || kind == ToolKind::Execute) {
            *auto = true;
        }
        is_edit(kind).then(|| id.to_string())
    }

    pub fn resolve_permission(&mut self, tool_id: &str, state: PermState) {
        for i in &mut self.items {
            if let Item::Permission(p) = i {
                if p.tool_id == tool_id && p.state == PermState::Waiting {
                    p.state = state;
                }
            }
        }
    }

    pub fn cancel_waiting(&mut self) {
        for i in &mut self.items {
            if let Item::Permission(p) = i {
                if p.state == PermState::Waiting {
                    p.state = PermState::Cancelled;
                }
            }
        }
    }

    /// The newest path a tool touched inside a Claude Code copy (`.claude\worktrees\…`): a diff
    /// path, or a word of its title or detail that looks like one.
    pub fn worktree_hint(&self) -> Option<PathBuf> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Tool { info, .. } => info
                .diffs
                .iter()
                .map(|d| d.path.clone())
                .find(|p| in_copy(&p.to_string_lossy()))
                .or_else(|| {
                    info.title.split_whitespace().chain(info.detail.split_whitespace()).find(|w| in_copy(w)).map(|w| PathBuf::from(w.trim_matches(['"', '\'', '`'])))
                }),
            _ => None,
        })
    }

    /// How many different files the finished edits of this chat touched (for the 🤖 board).
    pub fn edited_files(&self) -> usize {
        let mut seen: HashSet<PathBuf> = HashSet::new();
        for i in &self.items {
            if let Item::Tool { info, .. } = i {
                if info.status == ToolStatus::Completed && is_edit(info.kind) {
                    seen.extend(info.diffs.iter().map(|d| d.path.clone()));
                }
            }
        }
        seen.len()
    }

    /// The newest permission still waiting: its tool id and the tool's title.
    pub fn waiting_card(&self) -> Option<(String, String)> {
        let id = self.items.iter().rev().find_map(|i| match i {
            Item::Permission(p) if p.state == PermState::Waiting => Some(p.tool_id.clone()),
            _ => None,
        })?;
        let title = self.items.iter().find_map(|i| match i {
            Item::Tool { info, .. } if info.id == id => Some(info.title.clone()),
            _ => None,
        });
        Some((id.clone(), title.unwrap_or(id)))
    }

    /// Paths of the diffs of a completed Edit/Delete/Move tool.
    pub fn edited_paths(&self, tool_id: &str) -> Vec<PathBuf> {
        self.items
            .iter()
            .find_map(|i| match i {
                Item::Tool { info, .. }
                    if info.id == tool_id
                        && info.status == ToolStatus::Completed
                        && is_edit(info.kind) =>
                {
                    Some(info.diffs.iter().map(|d| d.path.clone()).collect())
                }
                _ => None,
            })
            .unwrap_or_default()
    }
}

/// What goes after "Pensando…" while Claude works: the time of this turn and the tokens it added
/// to the context so far ("1m 14s · ↑ 16.3k tokens").
pub fn working_detail(secs: u64, tokens: Option<u64>) -> String {
    let time = match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {}s", s / 60, s % 60),
        s => format!("{}h {}m", s / 3600, (s % 3600) / 60),
    };
    match tokens.filter(|t| *t > 0) {
        None => time,
        Some(t) if t < 1000 => format!("{time} · ↑ {t} tokens"),
        Some(t) if t < 1_000_000 => format!("{time} · ↑ {:.1}k tokens", t as f64 / 1000.0),
        Some(t) => format!("{time} · ↑ {:.1}M tokens", t as f64 / 1_000_000.0),
    }
}

/// What Claude is doing right now, for the line above the text box while it works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Thinking,
    /// The title of the tool running now ("Edit app/page.tsx", "`npm install`").
    Tool(String),
    Writing,
    /// A permission card is waiting for an answer.
    NeedsYou,
}

/// From the conversation of the current turn (after the last message of the user).
pub fn activity(items: &[Item]) -> Activity {
    let turn = items.iter().rposition(|i| matches!(i, Item::User(_))).map_or(items, |u| &items[u + 1..]);
    if turn.iter().any(|i| matches!(i, Item::Permission(p) if p.state == PermState::Waiting)) {
        return Activity::NeedsYou;
    }
    match turn.last() {
        Some(Item::Tool { info, .. }) if matches!(info.status, ToolStatus::Pending | ToolStatus::InProgress) => Activity::Tool(info.title.clone()),
        Some(Item::Assistant(_)) => Activity::Writing,
        _ => Activity::Thinking,
    }
}
