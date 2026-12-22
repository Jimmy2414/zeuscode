//! The "Asistente" panel: the chat with Claude Code (bubbles, tool rows, permission cards and the
//! composer) plus the screens shown before the chat can start. It draws `model::chat::Chat` and emits
//! `AssistantEvent`s; the workspace owns the agent process and does every side effect.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::input::{InputEvent, Paste, Position, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, Sizable, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_agent::types::{SlashCommand, ToolKind, ToolStatus};
use zeus_core::{t, tf, Lang};

use super::assistant_card::{parse_markdown, render_diffs, render_permission, Block, DiffCache, Span};
use crate::model::chat::{should_autoscroll, Chat, ChatDot, FixAction, Item, Phase, PermState};

const LANG: Lang = Lang::Es;
const NODE_URL: &str = "https://nodejs.org";
/// Rows of the `/` list shown before it scrolls.
const SLASH_ROWS: usize = 8;
const SLASH_ROW_H: f32 = 26.;
/// A description longer than this is likely cut: the highlighted row then shows it whole in a card.
const SLASH_LONG_DESC: usize = 48;
/// Key context put around the text box while the `/` list is open, so its keys win over the box's.
const SLASH_CONTEXT: &str = "AiSlash";

actions!(assistant, [SlashUp, SlashDown, SlashAccept, SlashRun, SlashClose]);

/// Up/Down/Enter/Tab/Esc drive the `/` list while it is open (they beat the text box's own keys).
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("AiSlash > Input");
    cx.bind_keys([
        KeyBinding::new("up", SlashUp, ctx),
        KeyBinding::new("down", SlashDown, ctx),
        // Enter runs the highlighted command (like Claude Code); Tab only completes it, to add text.
        KeyBinding::new("enter", SlashRun, ctx),
        KeyBinding::new("tab", SlashAccept, ctx),
        KeyBinding::new("escape", SlashClose, ctx),
    ]);
}

/// Indices of the commands to list for the composer text: only while it is `/` plus a name being
/// typed (no space or new line yet); prefix match, case-insensitive; `/` alone lists all.
pub fn slash_filter(commands: &[SlashCommand], typed: &str) -> Vec<usize> {
    let Some(rest) = typed.strip_prefix('/') else { return Vec::new() };
    if rest.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let rest = rest.to_lowercase();
    commands.iter().enumerate().filter(|(_, c)| c.name.to_lowercase().starts_with(&rest)).map(|(i, _)| i).collect()
}

/// The `/command` of a message when Claude Code does not offer it in this chat (terminal-only ones
/// like `/mcp` or `/config` never arrive through ACP): it would be sent and nothing would happen.
/// `None` for known commands, ZeusCode's own `/model`, plain text, paths like `/src/x`, or before
/// the list arrived.
pub fn unknown_slash(commands: &[SlashCommand], text: &str) -> Option<String> {
    if commands.is_empty() {
        return None;
    }
    let name = text.strip_prefix('/')?.split_whitespace().next()?;
    if name.contains('/') || name.eq_ignore_ascii_case("model") {
        return None;
    }
    let known = commands.iter().any(|c| c.name.eq_ignore_ascii_case(name));
    (!known).then(|| name.to_string())
}

/// `"skill:backend-development:api-design"` → (`"skill:backend-development:"`, `"api-design"`).
pub fn split_namespace(name: &str) -> (&str, &str) {
    match name.rfind(':') {
        Some(i) => name.split_at(i + 1),
        None => ("", name),
    }
}

/// A notice shown at the top of the chat while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaudeBanner {
    /// The installed Claude Code is older than `MIN_CLAUDE_VERSION`.
    Outdated { version: String },
    /// The installed adapter is not the pinned one.
    AdapterOutdated { installed: String, pinned: String },
}

fn fix_label(a: FixAction) -> String {
    t(
        LANG,
        match a {
            FixAction::UpdateClaude => "ai.fix_update_claude",
            FixAction::Login => "ai.fix_login",
            FixAction::Retry => "ai.fix_retry",
            FixAction::UpdateAdapter => "ai.fix_update_adapter",
            FixAction::InstallClaude => "ai.fix_install_claude",
        },
    )
}

/// What the panel shows before (or instead of) the chat; the workspace decides it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    /// No project folder is open.
    NoFolder,
    /// Node.js was not found on this machine.
    NeedNode,
    /// The ACP adapter is not installed; `command` is the exact npm command, shown in mono.
    Install { command: String },
    /// The adapter is being installed.
    Installing,
    /// Claude Code is not installed; `command` is the official install line, shown in mono.
    NeedClaude { command: String },
    /// Everything is in place: the chat (and its `Phase`) is shown.
    Chat,
}

/// The file sent along with the next message, shown as a chip above the text box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub path: PathBuf,
    pub label: String,
    pub unsaved: bool,
    /// First and last selected line (1-based), when there is a selection.
    pub selection: Option<(u32, u32)>,
}

pub enum AssistantEvent {
    /// The user sent `text`; `attach` says whether the attachment chip was still on; `images` are
    /// the pasted screenshots (MIME type, bytes).
    Send { text: String, attach: bool, images: Vec<(String, Vec<u8>)> },
    /// Sent while Claude works: into the running turn.
    Steer { text: String, attach: bool, images: Vec<(String, Vec<u8>)> },
    Stop,
    Close,
    /// Answer to a permission card. `option_id: None` means Rechazar (the workspace picks the reject option).
    Answer { tool_id: String, option_id: Option<String>, save_first: bool },
    Install,
    OpenLogin,
    Retry,
    Restart,
    InstallClaude,
    UpdateClaude,
    UpdateAdapter,
    /// The button under a notice: run that fix.
    RunFix(FixAction),
    /// "Ver en grande" on a waiting edit card.
    OpenBigDiff { tool_id: String },
    /// The worktree bar: see the copy's changes, merge them into Juan's branch, or delete the copy.
    ViewWorktree,
    /// "Descargar Node.js" on the screen that says Node is missing.
    DownloadNode,
    /// "↶ Volver a antes de este mensaje": restore the checkpoint taken before it.
    Rewind { hash: String },
    /// The model menu (or `/model <name>`): switch the open chat's model.
    SetModel(String),
    /// ＋ in the header: a new chat.
    NewChat,
    /// 2-C: the mode menu (🎓 Pistas / 🧭 Guiado / ⚡ Directo).
    SetAiMode(crate::model::modes::AiMode),
    MergeWorktree,
    DiscardWorktree,
}

/// The bar above the composer when the open chat works in a Claude Code copy (worktree).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeBar {
    pub branch: String,
    /// Files changed in the copy against Juan's branch.
    pub files: usize,
    /// "Unir a mi rama" already worked: the bar offers "Borrar la copia".
    pub merged: bool,
    /// A merge or a discard is running.
    pub working: bool,
}

impl EventEmitter<AssistantEvent> for AssistantPanel {}

pub struct AssistantPanel {
    /// Calma/Foco: messages as plain text with who speaks, no bubbles or borders.
    pub plain: bool,
    /// Every chat of the project that was opened in this session, by chat id.
    chats: HashMap<String, Chat>,
    /// The chat on screen.
    active: Option<String>,
    /// Per chat: what was sent while Claude was working; it goes out when the turn ends.
    queued: HashMap<String, Queued>,
    /// Per chat: messages sent into the running turn, waiting for Claude Code to say it took them.
    steering: HashMap<String, std::collections::VecDeque<Queued>>,
    /// Per chat working now: when the turn started and the context used then (for "↑ N tokens").
    turns: HashMap<String, (std::time::Instant, Option<u64>)>,
    /// Shown while no chat is open (a folder without chats yet).
    blank: Chat,
    /// Unsent text of the chats not on screen.
    drafts: HashMap<String, String>,
    /// The open chat's title (empty: "Chat nuevo").
    title: String,
    /// Where each chat not on screen was scrolled to.
    offsets: HashMap<String, Point<Pixels>>,
    /// The open chat's copy (worktree), if it works in one.
    worktree: Option<WorktreeBar>,
    /// Screenshots pasted with Ctrl+V, sent with the next message.
    images: Vec<(String, Vec<u8>)>,
    /// Checkpoints taken before each message: chat id → (index of the user bubble → commit).
    rewind: HashMap<String, HashMap<usize, String>>,
    /// 2-C: each chat's AI mode.
    ai_modes: HashMap<String, crate::model::modes::AiMode>,
    /// The text that was flagged as holding a secret: sending it again unchanged confirms.
    secret_ok: Option<String>,
    /// Each chat's context use: (tokens used, window size).
    usage: HashMap<String, (u64, u64)>,
    /// Each chat's models: the one in use and the ones offered.
    models: HashMap<String, (String, Vec<zeus_agent::types::ModelChoice>)>,
    setup: Setup,
    dirty_paths: HashSet<PathBuf>,
    attachment: Option<Attachment>,
    /// The chip's ✕ turns the attachment off until another file becomes the attachment.
    attach_on: bool,
    input: Entity<TextareaState>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// Thoughts the user unfolded (by item index).
    open_thoughts: HashSet<usize>,
    diffs: DiffCache,
    banner: Option<ClaudeBanner>,
    /// Highlighted row of the `/` list (an index into its matches).
    slash_sel: usize,
    /// Esc closed the `/` list; it opens again when the text changes.
    slash_closed: bool,
    slash_scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl AssistantPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).submit_on_enter(true).placeholder(t(LANG, "ai.placeholder")));
        let subs = vec![cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            // with submit_on_enter, plain Enter (and Ctrl+Enter) sends; Shift+Enter inserts a new line
            match ev {
                InputEvent::PressEnter { shift: false, .. } => this.send(window, cx),
                InputEvent::Change => {
                    this.slash_sel = 0;
                    this.slash_closed = false;
                    cx.notify();
                }
                _ => {}
            }
        })];
        // "Pensando… (1m 14s · ↑ 16.3k tokens)" moves every second while a chat works.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let alive = this.update(cx, |this, cx| {
                if !this.turns.is_empty() {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();
        AssistantPanel {
            plain: false,
            chats: HashMap::new(),
            active: None,
            queued: HashMap::new(),
            steering: HashMap::new(),
            turns: HashMap::new(),
            blank: Chat::default(),
            drafts: HashMap::new(),
            title: String::new(),
            offsets: HashMap::new(),
            worktree: None,
            images: Vec::new(),
            rewind: HashMap::new(),
            models: HashMap::new(),
            usage: HashMap::new(),
            secret_ok: None,
            ai_modes: HashMap::new(),
            setup: Setup::NoFolder,
            dirty_paths: HashSet::new(),
            attachment: None,
            attach_on: true,
            input,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            open_thoughts: HashSet::new(),
            diffs: DiffCache::default(),
            banner: None,
            slash_sel: 0,
            slash_closed: false,
            slash_scroll: ScrollHandle::new(),
            _subs: subs,
        }
    }

    /// The chat on screen.
    pub fn chat(&self) -> &Chat {
        self.active.as_ref().and_then(|id| self.chats.get(id)).unwrap_or(&self.blank)
    }

    /// The conversation on screen; call `after_batch` (or `cx.notify()`) after changing it.
    pub fn chat_mut(&mut self) -> &mut Chat {
        match self.active.as_ref().and_then(|id| self.chats.get_mut(id)) {
            Some(c) => c,
            None => &mut self.blank,
        }
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Any chat opened in this session (also the ones not on screen).
    pub fn chat_by_id(&self, id: &str) -> Option<&Chat> {
        self.chats.get(id)
    }

    /// The chat with this id, created empty if it was never opened.
    pub fn chat_by_id_mut(&mut self, id: &str) -> &mut Chat {
        self.chats.entry(id.to_string()).or_default()
    }

    /// The dot of a chat for the list (`Idle` if it was never opened).
    pub fn dot(&self, id: &str) -> ChatDot {
        self.chats.get(id).map_or(ChatDot::Idle, Chat::dot)
    }

    /// Puts chat `id` on screen. The text box keeps each chat's unsent text.
    pub fn show_chat(&mut self, id: &str, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.title = title.to_string();
        if self.active.as_deref() == Some(id) {
            cx.notify();
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        if let Some(old) = self.active.take() {
            if let Some(c) = self.chats.get_mut(&old) {
                c.set_seen(false);
            }
            self.offsets.insert(old.clone(), self.scroll.offset());
            self.drafts.insert(old, typed);
        }
        self.chat_by_id_mut(id).set_seen(true);
        self.active = Some(id.to_string());
        self.worktree = None; // the workspace sets the new chat's bar
        let draft = self.drafts.remove(id).unwrap_or_default();
        self.input.update(cx, |s, cx| s.set_value(draft, window, cx));
        self.open_thoughts.clear();
        self.diffs.clear();
        self.slash_sel = 0;
        // Back where it was read; a chat seen for the first time opens at its end.
        match self.offsets.remove(id) {
            Some(o) => self.scroll.set_offset(o),
            None => self.scroll.scroll_to_bottom(),
        }
        cx.notify();
    }

    pub fn set_ai_mode(&mut self, chat: &str, mode: crate::model::modes::AiMode, cx: &mut Context<Self>) {
        self.ai_modes.insert(chat.to_string(), mode);
        cx.notify();
    }

    /// The open chat's AI mode.
    pub fn active_mode(&self) -> crate::model::modes::AiMode {
        self.active.as_ref().and_then(|c| self.ai_modes.get(c)).copied().unwrap_or_default()
    }

    /// Under the last answer: "💡 Otra pista" in Pistas, "Elegir A/B/C" in Guiado (between turns).
    fn render_mode_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::model::modes::{options_in, AiMode};
        if self.chat().phase != Phase::Ready {
            return None;
        }
        let last = self.chat().items.iter().rev().find_map(|i| match i {
            Item::Assistant(t) => Some(t.clone()),
            Item::User(_) => Some(String::new()),
            _ => None,
        })?;
        if last.is_empty() {
            return None;
        }
        let panel = cx.entity();
        // The options of an answer (Guiado, or the bug flow in any mode) become buttons.
        let opts = options_in(&last);
        if !opts.is_empty() {
            return Some(
                h_flex()
                    .px_3()
                    .gap_1()
                    .children(opts.into_iter().map(|c| {
                        let p = panel.clone();
                        Button::new(("ai-pick", c as usize)).xsmall().outline().label(tf(LANG, "mode.pick", &[("x", &c.to_string())])).on_click(move |_, _, cx| {
                            p.update(cx, |_, cx| cx.emit(AssistantEvent::Send { text: tf(LANG, "mode.pick_ask", &[("x", &c.to_string())]), attach: false, images: Vec::new() }));
                        })
                    }))
                    .into_any_element(),
            );
        }
        match self.active_mode() {
            AiMode::Pistas => {
                let p = panel.clone();
                Some(
                    h_flex()
                        .px_3()
                        .child(Button::new("ai-hint").xsmall().outline().label(t(LANG, "mode.next_hint")).on_click(move |_, _, cx| {
                            p.update(cx, |_, cx| cx.emit(AssistantEvent::Send { text: t(LANG, "mode.next_hint_ask"), attach: false, images: Vec::new() }));
                        }))
                        .into_any_element(),
                )
            }
            AiMode::Guiado => {
                let opts = options_in(&last);
                if opts.is_empty() {
                    return None;
                }
                Some(
                    h_flex()
                        .px_3()
                        .gap_1()
                        .children(opts.into_iter().map(|c| {
                            let p = panel.clone();
                            Button::new(("ai-pick", c as usize)).xsmall().outline().label(tf(LANG, "mode.pick", &[("x", &c.to_string())])).on_click(move |_, _, cx| {
                                p.update(cx, |_, cx| cx.emit(AssistantEvent::Send { text: tf(LANG, "mode.pick_ask", &[("x", &c.to_string())]), attach: false, images: Vec::new() }));
                            })
                        }))
                        .into_any_element(),
                )
            }
            AiMode::Directo => None,
        }
    }

    pub fn set_usage(&mut self, chat: &str, used: u64, size: u64, cx: &mut Context<Self>) {
        self.usage.insert(chat.to_string(), (used, size));
        cx.notify();
    }

    /// How full the open chat's context is (0–100), once Claude reported it.
    pub fn active_context(&self) -> Option<u8> {
        let (used, size) = self.active.as_ref().and_then(|c| self.usage.get(c))?;
        Some(crate::model::chat::context_percent(*used, *size))
    }

    pub fn set_models(&mut self, chat: &str, current: String, options: Vec<zeus_agent::types::ModelChoice>, cx: &mut Context<Self>) {
        self.models.insert(chat.to_string(), (current, options));
        cx.notify();
    }

    fn active_models(&self) -> Option<&(String, Vec<zeus_agent::types::ModelChoice>)> {
        self.active.as_ref().and_then(|c| self.models.get(c))
    }

    /// `/model` typed in the box: with a name it switches (Enter would otherwise send text that does
    /// nothing); alone it says where the menu is. `true` when it was handled.
    fn handle_model_command(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(rest) = text.strip_prefix("/model") else { return false };
        if !(rest.is_empty() || rest.starts_with(' ')) {
            return false;
        }
        let want = rest.trim().to_lowercase();
        let found = self.active_models().and_then(|(_, opts)| {
            opts.iter().find(|m| !want.is_empty() && (m.id.to_lowercase() == want || m.name.to_lowercase().contains(&want))).map(|m| m.id.clone())
        });
        match found {
            Some(id) => {
                cx.emit(AssistantEvent::SetModel(id));
                self.input.update(cx, |s, cx| s.clean(window, cx));
            }
            None => self.chat_mut().items.push(Item::Notice("ai.model_hint", String::new(), None)),
        }
        cx.notify();
        true
    }

    pub fn set_rewind_point(&mut self, chat: &str, user_index: usize, hash: String, cx: &mut Context<Self>) {
        self.rewind.entry(chat.to_string()).or_default().insert(user_index, hash);
        cx.notify();
    }

    pub fn set_worktree(&mut self, bar: Option<WorktreeBar>, cx: &mut Context<Self>) {
        if self.worktree != bar {
            self.worktree = bar;
            cx.notify();
        }
    }

    /// Puts `text` in the text box (for example a request for the chat), cursor at the end.
    pub fn set_input_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
        self.focus_input(window, cx);
    }

    /// Ctrl+V with a screenshot in the clipboard: it becomes a chip (the text box gets nothing).
    /// Text pastes go on to the text box as usual.
    fn paste_image(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let mut got = false;
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry {
                self.images.push((img.format.mime_type().to_string(), img.bytes.clone()));
                got = true;
            }
        }
        if got {
            cx.notify();
        }
        got
    }

    /// The worktree bar: shown only between turns.
    fn render_worktree_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = self.worktree.as_ref()?;
        if matches!(self.chat().phase, Phase::Busy | Phase::Dead(_)) || self.chat().replaying() {
            return None;
        }
        let theme = cx.theme().clone();
        let text = if bar.merged {
            format!("🌳 {} · {}", bar.branch, t(LANG, "wt.merged"))
        } else {
            format!("{} · {}", tf(LANG, "wt.working", &[("branch", &bar.branch)]), tf(LANG, "wt.files", &[("n", &bar.files.to_string())]))
        };
        let mut row = h_flex().gap_1().flex_wrap().child(Button::new("wt-view").xsmall().ghost().label(t(LANG, "wt.view")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::ViewWorktree))));
        if !bar.merged {
            row = row.child(Button::new("wt-merge").xsmall().primary().label(t(LANG, "wt.merge")).disabled(bar.working || bar.files == 0).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::MergeWorktree))));
        }
        let discard = if bar.merged { "wt.delete_copy" } else { "wt.discard" };
        row = row.child(Button::new("wt-discard").xsmall().ghost().label(t(LANG, discard)).disabled(bar.working).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::DiscardWorktree))));
        Some(
            v_flex()
                .mx_3()
                .mb_1()
                .px_3()
                .py_2()
                .gap_1()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.green.opacity(0.3))
                .bg(theme.green.opacity(0.06))
                .child(div().text_xs().text_color(theme.secondary_foreground).child(text))
                .child(row)
                .into_any_element(),
        )
    }

    pub fn set_title(&mut self, title: &str, cx: &mut Context<Self>) {
        if self.title != title {
            self.title = title.to_string();
            cx.notify();
        }
    }

    /// Forgets a deleted chat; if it was on screen, nothing is until another one is shown.
    pub fn remove_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        self.chats.remove(id);
        self.drafts.remove(id);
        self.offsets.remove(id);
        if self.active.as_deref() == Some(id) {
            self.active = None;
            self.title.clear();
        }
        cx.notify();
    }

    /// Another folder: no chat of the old one stays.
    pub fn clear_chats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chats.clear();
        self.drafts.clear();
        self.offsets.clear();
        self.active = None;
        self.title.clear();
        self.blank = Chat::default();
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.open_thoughts.clear();
        self.diffs.clear();
        cx.notify();
    }

    /// Starts the open chat over, empty (Reiniciar chat, or before its history is loaded again).
    pub fn reset_chat(&mut self, cx: &mut Context<Self>) {
        *self.chat_mut() = Chat::default();
        self.chat_mut().set_seen(true);
        self.open_thoughts.clear();
        self.diffs.clear();
        cx.notify();
    }

    pub fn set_setup(&mut self, s: Setup, cx: &mut Context<Self>) {
        if self.setup != s {
            self.setup = s;
            cx.notify();
        }
    }

    pub fn set_claude_banner(&mut self, b: Option<ClaudeBanner>, cx: &mut Context<Self>) {
        if self.banner != b {
            self.banner = b;
            cx.notify();
        }
    }

    /// Indices into `chat.commands` that the `/` list shows now (empty: the list is closed).
    fn slash_matches(&self, cx: &App) -> Vec<usize> {
        if self.slash_closed || self.chat().commands.is_empty() {
            return Vec::new();
        }
        slash_filter(&self.chat().commands, &self.input.read(cx).value())
    }

    fn slash_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.slash_matches(cx).len();
        if n == 0 {
            return;
        }
        self.slash_sel = if down { (self.slash_sel + 1) % n } else { (self.slash_sel + n - 1) % n };
        self.slash_scroll.scroll_to_item(self.slash_sel);
        cx.notify();
    }

    /// Puts `/name ` in the box, with the cursor at its end; the list closes (the text has a space).
    fn slash_accept(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&i) = self.slash_matches(cx).get(row) else { return };
        let text = format!("/{} ", self.chat().commands[i].name);
        let col = text.encode_utf16().count() as u32;
        self.input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.set_cursor_position(Position::new(0, col), window, cx);
        });
        self.slash_sel = 0;
        cx.notify();
    }

    /// Paths of the open tabs with unsaved changes: their cards say "Guardar y aceptar".
    pub fn set_dirty_paths(&mut self, paths: HashSet<PathBuf>) {
        self.dirty_paths = paths;
    }

    /// The active file (or selection) to send with the next message. A different file turns the chip back on.
    pub fn set_attachment(&mut self, a: Option<Attachment>) {
        if a.as_ref().map(|a| &a.path) != self.attachment.as_ref().map(|a| &a.path) {
            self.attach_on = true;
        }
        self.attachment = a;
    }

    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Call after applying a batch of agent events: follows the bottom only if the user was already there.
    pub fn after_batch(&mut self, cx: &mut Context<Self>) {
        // offset and max_offset are still from the last frame, before the new content
        let from_bottom = f32::from(self.scroll.max_offset().y) + f32::from(self.scroll.offset().y);
        if should_autoscroll(from_bottom) {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// Emits `Send`; the text stays in the box until the workspace has handed it to the agent
    /// (it then calls [`Self::clear_input`]), so it is never lost when Claude is not connected.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self.chat().phase == Phase::Busy;
        if self.chat().phase != Phase::Ready && !busy {
            return;
        }
        let text = self.input.read(cx).value().trim().to_string();
        if !busy && self.handle_model_command(&text, window, cx) {
            return;
        }
        // 🛡️ A key or token in the message: warn once; Enter again with the same text sends it.
        if let Some(kind) = crate::model::secrets::looks_secret(&text) {
            if self.secret_ok.as_deref() != Some(text.as_str()) {
                self.secret_ok = Some(text.clone());
                self.chat_mut().items.push(Item::Notice("ai.secret_warning", kind.to_string(), None));
                self.after_batch(cx);
                return;
            }
        }
        self.secret_ok = None;
        if let Some(name) = unknown_slash(&self.chat().commands, &text) {
            self.chat_mut().items.push(Item::Notice("ai.slash_unknown", name, None));
            self.after_batch(cx);
            return;
        }
        if text.is_empty() && self.images.is_empty() {
            return;
        }
        self.scroll.scroll_to_bottom();
        let attach = self.attach_on && self.attachment.is_some();
        // Claude is working: the message joins the running turn, as in Claude Code's terminal. If the
        // agent cannot take it, it waits for the turn to end (see `steered`).
        if busy {
            if let Some(id) = self.active.clone() {
                let q = Queued { text: text.clone(), attach, images: self.images.drain(..).collect() };
                self.steering.entry(id).or_default().push_back(q.clone());
                self.input.update(cx, |s, cx| s.clean(window, cx));
                cx.emit(AssistantEvent::Steer { text: q.text, attach: q.attach, images: q.images });
                cx.notify();
            }
            return;
        }
        cx.emit(AssistantEvent::Send { text, attach, images: self.images.clone() });
    }

    /// A permission waiting for you, pinned right above the box (the card itself may be far up the
    /// chat): what Claude wants to run or edit, with ✓ Permitir and Rechazar.
    fn render_waiting(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let card = self.chat().items.iter().rev().find_map(|i| match i {
            Item::Permission(p) if p.state == PermState::Waiting => Some(p.clone()),
            _ => None,
        })?;
        let tool = self.chat().items.iter().find_map(|i| match i {
            Item::Tool { info, .. } if info.id == card.tool_id => Some(info.clone()),
            _ => None,
        });
        let theme = cx.theme();
        let what = match &tool {
            Some(tl) if !tl.diffs.is_empty() => tf(LANG, "ai.perm.edit", &[("file", &tl.diffs[0].path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())]),
            Some(tl) => {
                let cmd = if tl.detail.is_empty() { tl.title.clone() } else { tl.detail.clone() };
                cmd.lines().next().unwrap_or("").chars().take(90).collect()
            }
            None => t(LANG, "ai.perm.run"),
        };
        let dirty = tool.as_ref().is_some_and(|tl| tl.diffs.iter().any(|d| self.dirty_paths.contains(&d.path)));
        let once = super::assistant_card::accept_option(&card.options);
        let (id_a, id_r) = (card.tool_id.clone(), card.tool_id.clone());
        let btn = |id: &'static str, label: String| div().id(id).px_3().py_1().rounded(px(6.)).border_1().text_sm().font_weight(FontWeight::SEMIBOLD).cursor_pointer().child(label);
        Some(
            v_flex()
                .gap_2()
                .p_2()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.warning)
                .bg(theme.warning.opacity(0.08))
                .child(div().text_sm().text_color(theme.warning).font_weight(FontWeight::SEMIBOLD).child(t(LANG, "ai.waiting_title")))
                .child(div().text_xs().font_family(theme.mono_font_family.clone()).text_color(theme.foreground).child(what))
                .child(
                    h_flex()
                        .gap_2()
                        .children(once.map(|once| {
                            btn("ai-bar-accept", format!("✓ {}", t(LANG, "ai.accept")))
                                .bg(theme.green.opacity(0.15))
                                .border_color(theme.green.opacity(0.4))
                                .text_color(theme.green)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(AssistantEvent::Answer { tool_id: id_a.clone(), option_id: Some(once.clone()), save_first: dirty });
                                }))
                        }))
                        .child(btn("ai-bar-reject", t(LANG, "ai.reject")).border_color(theme.border).text_color(theme.secondary_foreground).on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(AssistantEvent::Answer { tool_id: id_r.clone(), option_id: None, save_first: false });
                        })))
                        .child(btn("ai-bar-see", t(LANG, "ai.waiting_see")).border_color(theme.border).text_color(theme.muted_foreground).on_click(cx.listener(|this, _, _, cx| {
                            this.scroll.scroll_to_bottom();
                            cx.notify();
                        }))),
                ),
        )
    }

    /// Right above the box while Claude works: what it is doing, the time and the tokens, with a
    /// star that turns every second ("✻ Editando app/page.tsx… (1m 14s · ↑ 16.3k tokens)").
    fn render_working(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use crate::model::chat::{activity, working_detail, Activity};
        let id = self.active.as_ref()?;
        let (since, start) = self.turns.get(id)?;
        let theme = cx.theme();
        let secs = since.elapsed().as_secs();
        let tokens = match (start, self.usage.get(id).map(|u| u.0)) {
            (Some(a), Some(b)) => Some(b.saturating_sub(*a)),
            _ => None,
        };
        let act = activity(&self.chat().items);
        if act == Activity::NeedsYou {
            return None; // the permission bar says it, with its buttons
        }
        let what = match &act {
            Activity::Thinking => t(LANG, "ai.act_thinking"),
            Activity::Writing => t(LANG, "ai.act_writing"),
            Activity::NeedsYou => t(LANG, "ai.act_needs_you"),
            Activity::Tool(title) => {
                let short: String = title.lines().next().unwrap_or("").chars().take(60).collect();
                tf(LANG, "ai.act_tool", &[("msg", &short)])
            }
        };
        let star = ["✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳"][(secs % 8) as usize];
        let color = if act == Activity::NeedsYou { theme.warning } else { theme.yellow };
        Some(
            h_flex()
                .gap_2()
                .px_1()
                .text_sm()
                .child(div().text_color(color).font_weight(FontWeight::BOLD).child(star))
                .child(div().text_color(color).child(what))
                .child(div().text_color(theme.muted_foreground).child(format!("({})", working_detail(secs, tokens)))),
        )
    }

    /// "⏳ Se manda cuando Claude termine: …" above the box, with ✕ to drop it.
    fn render_queued(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.active.clone()?;
        if let Some(q) = self.steering.get(&id).and_then(|v| v.back()) {
            let preview: String = q.text.lines().next().unwrap_or("").chars().take(80).collect();
            return Some(
                h_flex()
                    .px_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tf(LANG, "ai.steering", &[("text", &preview)]))
                    .into_any_element(),
            );
        }
        let q = self.queued.get(&id)?;
        let theme = cx.theme();
        let preview: String = q.text.lines().next().unwrap_or("").chars().take(80).collect();
        Some(
            h_flex()
                .gap_1()
                .pl_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .text_xs()
                .child(div().flex_1().text_color(theme.muted_foreground).child(tf(LANG, "ai.queued", &[("text", &preview)])))
                .child(Button::new("ai-unqueue").xsmall().ghost().label("✕").on_click(cx.listener(move |this, _, _, cx| {
                    this.queued.remove(&id);
                    cx.notify();
                })))
                .into_any_element(),
        )
    }

    /// Starts the clock of the chats that began working and stops the ones that finished. The
    /// token count starts at the context used when the turn started (or at Claude's first report).
    fn sync_turns(&mut self) {
        let busy: Vec<String> = self.chats.iter().filter(|(_, c)| c.phase == Phase::Busy).map(|(id, _)| id.clone()).collect();
        self.turns.retain(|id, _| busy.contains(id));
        for id in busy {
            let used = self.usage.get(&id).map(|u| u.0);
            let turn = self.turns.entry(id).or_insert((std::time::Instant::now(), used));
            if turn.1.is_none() {
                turn.1 = used;
            }
        }
    }

    /// Claude Code's answer to the oldest message sent into the turn: taken, it shows as your bubble;
    /// refused, it joins the ones that go out when the turn ends.
    pub fn steered(&mut self, chat: &str, ok: bool, cx: &mut Context<Self>) {
        let Some(q) = self.steering.get_mut(chat).and_then(|v| v.pop_front()) else { return };
        if ok {
            let c = self.chat_by_id_mut(chat);
            c.items.push(Item::User(q.text));
            c.phase = Phase::Busy;
        } else {
            let w = self.queued.entry(chat.to_string()).or_default();
            w.text = if w.text.is_empty() { q.text } else { format!("{}\n\n{}", w.text, q.text) };
            w.attach |= q.attach;
            w.images.extend(q.images);
        }
        cx.notify();
    }

    /// The message waiting for this chat's turn to end, taken out (the workspace sends it).
    pub fn take_queued(&mut self, chat: &str, cx: &mut Context<Self>) -> Option<Queued> {
        let q = self.queued.remove(chat);
        cx.notify();
        q
    }

    /// Empties the text box: called by the workspace once the message went to the agent.
    pub fn clear_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.images.clear();
        self.input.update(cx, |s, cx| s.clean(window, cx));
    }

    /// Esc rejects the newest card that is still waiting.
    fn reject_waiting(&mut self, cx: &mut Context<Self>) -> bool {
        let waiting = self.chat().items.iter().rev().find_map(|i| match i {
            Item::Permission(p) if p.state == PermState::Waiting => Some(p.tool_id.clone()),
            _ => None,
        });
        match waiting {
            Some(tool_id) => {
                cx.emit(AssistantEvent::Answer { tool_id, option_id: None, save_first: false });
                true
            }
            None => false,
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let phase = match self.chat().phase {
            Phase::Busy => Some(t(LANG, "ai.thinking")),
            Phase::Ready => Some(t(LANG, "ai.ready")),
            Phase::Connecting if self.chat().replaying() => Some(t(LANG, "chats.loading")),
            Phase::Connecting if self.setup == Setup::Chat => Some(t(LANG, "ai.connecting")),
            _ => None,
        };
        let busy = self.chat().phase == Phase::Busy;
        let panel = cx.entity();
        h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .size(px(22.))
                    .flex_none()
                    .rounded(px(6.))
                    .bg(linear_gradient(135., linear_color_stop(theme.magenta, 0.), linear_color_stop(theme.cyan, 1.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(white())
                    .child("AI"),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(theme.foreground)
                            .child(if self.title.is_empty() { t(LANG, "chats.untitled") } else { self.title.clone() }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child({
                                let mut wt = self.worktree.as_ref().map(|w| format!(" · 🌳 {}", w.branch)).unwrap_or_default();
                                if let Some(pct) = self.active_context() {
                                    wt.push_str(&format!(" · 🧠 {pct}%"));
                                }
                                match phase {
                                    Some(p) => format!("Claude Code{wt} · {p}"),
                                    None => format!("Claude Code{wt}"),
                                }
                            }),
                    ),
            )
            .child({
                use crate::model::modes::AiMode;
                let mode = self.active_mode();
                let p = panel.clone();
                Button::new("ai-mode").xsmall().ghost().label(format!("{} {} ▾", mode.icon(), t(LANG, &format!("mode.{}", mode.id())))).tooltip(t(LANG, "mode.tip")).dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for m in AiMode::ALL {
                        let p = p.clone();
                        let label = format!("{} {} · {}", m.icon(), t(LANG, &format!("mode.{}", m.id())), t(LANG, &format!("mode.{}_desc", m.id())));
                        menu = menu.item(PopupMenuItem::new(label).checked(m == mode).on_click(move |_, _, cx| {
                            p.update(cx, |_, cx| cx.emit(AssistantEvent::SetAiMode(m)));
                        }));
                    }
                    menu
                })
            })
            .when_some(self.active_models().cloned(), |h, (current, options)| {
                let name = options.iter().find(|m| m.id == current).map(|m| m.name.clone()).unwrap_or(current.clone());
                let panel = panel.clone();
                h.child(Button::new("ai-model").xsmall().ghost().label(format!("{name} ▾")).tooltip(t(LANG, "ai.model")).dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for m in options.iter() {
                        let (id, p) = (m.id.clone(), panel.clone());
                        let label = match &m.description { Some(d) => format!("{} · {d}", m.name), None => m.name.clone() };
                        menu = menu.item(PopupMenuItem::new(label).checked(m.id == current).on_click(move |_, _, cx| {
                            p.update(cx, |_, cx| cx.emit(AssistantEvent::SetModel(id.clone())));
                        }));
                    }
                    menu
                }))
            })
            .child(Button::new("ai-new-chat").xsmall().ghost().label("＋").tooltip(t(LANG, "chats.new")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::NewChat))))
            .when(busy, |h| {
                h.child(Button::new("ai-stop-top").xsmall().ghost().label("⏹").tooltip(t(LANG, "ai.stop")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Stop))))
            })
            .child(Button::new("ai-close").xsmall().ghost().label("✕").tooltip(t(LANG, "ai.close")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Close))))
    }

    /// A centered message for the screens before the chat.
    fn render_setup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let msg = |key: &str| div().text_sm().text_color(theme.muted_foreground).child(t(LANG, key));
        let col = v_flex()
            .max_w(px(320.))
            .p_5()
            .gap_3()
            .items_center()
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .child(img(logo()).size(px(44.)));
        let el = match (&self.setup, &self.chat().phase) {
            (Setup::NoFolder, _) => col.child(msg("ai.no_folder")),
            (Setup::NeedNode, _) => col
                .child(div().text_sm().text_color(theme.warning).child(t(LANG, "ai.need_node")))
                .child(Button::new("ai-node-dl").small().primary().label(t(LANG, "ai.download_node")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::DownloadNode))))
                .child(Button::new("ai-node").xsmall().link().label(NODE_URL).on_click(|_, _, cx| cx.open_url(NODE_URL))),
            (Setup::Install { command }, _) => col
                .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "ai.install_title")))
                .child(div().px_2().py_1().rounded_md().bg(theme.secondary).font_family(theme.mono_font_family.clone()).text_xs().child(command.clone()))
                .child(Button::new("ai-install").small().primary().label(t(LANG, "ai.install")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Install)))),
            (Setup::Installing, _) => col.child(msg("ai.installing")),
            (Setup::NeedClaude { command }, _) => col
                .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "ai.need_claude_title")))
                .child(div().px_2().py_1().rounded_md().bg(theme.secondary).font_family(theme.mono_font_family.clone()).text_xs().child(command.clone()))
                .child(Button::new("ai-install-claude").small().primary().label(t(LANG, "ai.install_in_terminal")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::InstallClaude))))
                .child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "ai.need_claude_hint")))
                .child(Button::new("ai-check-again").small().outline().label(t(LANG, "ai.check_again")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Retry)))),
            (Setup::Chat, Phase::NeedsLogin) => col
                .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "ai.login_title")))
                .child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "ai.login_hint")))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("ai-login").small().primary().label(t(LANG, "ai.open_terminal")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::OpenLogin))))
                        .child(Button::new("ai-retry").small().outline().label(t(LANG, "ai.retry")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Retry)))),
                ),
            (Setup::Chat, Phase::Connecting) if self.chat().items.is_empty() && self.chat().replaying() => col.child(msg("chats.loading")),
            (Setup::Chat, Phase::Connecting) if self.chat().items.is_empty() => col.child(msg("ai.connecting")),
            _ => return None,
        };
        Some(v_flex().flex_1().p_4().items_center().justify_center().child(el).into_any_element())
    }

    fn render_item(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let item = self.chat().items[i].clone();
        match &item {
            Item::User(text) => {
                let copy = text.clone();
                let group: SharedString = format!("ai-user-{i}").into();
                let busy = self.chat().phase == Phase::Busy;
                let point = self.active.as_ref().and_then(|c| self.rewind.get(c)).and_then(|m| m.get(&i)).cloned().filter(|_| !busy);
                let rewind = point.map(|hash| {
                    div()
                        .id(("ai-rewind", i))
                        .text_size(px(11.))
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.yellow))
                        .opacity(0.)
                        .group_hover(group.clone(), |s| s.opacity(1.))
                        .child(t(LANG, "rewind.link"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AssistantEvent::Rewind { hash: hash.clone() })))
                });
                if self.plain {
                    return v_flex()
                        .relative()
                        .group(group.clone())
                        .gap(px(2.))
                        .text_sm()
                        .child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "ai.who_you")))
                        .child(div().text_color(theme.foreground).child(text.clone()))
                        .children(rewind)
                        .child(copy_button(("ai-copy-u", i), copy, group))
                        .into_any_element();
                }
                h_flex()
                    .justify_end()
                    .child(
                        v_flex()
                            .relative()
                            .group(group.clone())
                            .max_w(relative(0.85))
                            .px(px(12.))
                            .py(px(10.))
                            .rounded(px(10.))
                            .bg(theme.yellow.opacity(0.08))
                            .border_1()
                            .border_color(theme.yellow.opacity(0.25))
                            .text_sm()
                            .text_color(theme.foreground)
                            .child(text.clone())
                            .children(rewind)
                            .child(copy_button(("ai-copy-u", i), copy, group)),
                    )
                    .into_any_element()
            }
            Item::Assistant(text) => render_assistant(i, text, &theme, self.plain),
            Item::Thought(text) => {
                let open = self.open_thoughts.contains(&i);
                v_flex()
                    .id(("ai-thought", i))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(t(LANG, "ai.thought"))
                    .when(open, |d| d.child(div().pl_4().italic().child(text.clone())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.open_thoughts.remove(&i) {
                            this.open_thoughts.insert(i);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Item::Tool { info, auto_allowed, open } => {
                let (icon, color) = match info.status {
                    ToolStatus::Pending | ToolStatus::InProgress => ("⏳", theme.yellow),
                    ToolStatus::Completed => ("✓", theme.green),
                    ToolStatus::Failed => ("✖", theme.red),
                };
                let show_diff = *auto_allowed && info.status == ToolStatus::Completed && matches!(info.kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move) && !info.diffs.is_empty();
                let diff = show_diff.then(|| render_diffs(&info.id, &info.diffs, &mut self.diffs, &theme));
                let detail = (*open && !info.detail.is_empty()).then(|| {
                    div().px_2().py_1().rounded_md().bg(theme.secondary).font_family(theme.mono_font_family.clone()).text_xs().child(info.detail.clone())
                });
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .id(("ai-tool", i))
                            .cursor_pointer()
                            .gap_2()
                            .font_family(theme.mono_font_family.clone())
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.text_color(theme.secondary_foreground))
                            .child(div().text_color(theme.muted_foreground).child(if *open { "▾" } else { "▸" }))
                            .child(div().flex_1().overflow_hidden().text_ellipsis().whitespace_nowrap().child(info.title.clone()))
                            .child(div().text_color(color).child(icon))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Item::Tool { open, .. }) = this.chat_mut().items.get_mut(i) {
                                    *open = !*open;
                                }
                                cx.notify();
                            })),
                    )
                    .when(*auto_allowed, |c| {
                        c.child(h_flex().child(div().text_size(px(10.)).text_color(theme.muted_foreground).px_2().rounded_full().border_1().border_color(theme.border).bg(theme.secondary).child(t(LANG, "ai.auto_allowed"))))
                    })
                    .children(detail)
                    .children(diff)
                    .into_any_element()
            }
            Item::Permission(card) => {
                let card = card.clone();
                let tool = self.chat().items.iter().find_map(|it| match it {
                    Item::Tool { info, .. } if info.id == card.tool_id => Some(info.clone()),
                    _ => None,
                });
                render_permission(i, &card, tool.as_ref(), &self.dirty_paths, &mut self.diffs, cx)
            }
            Item::Notice(key, arg, action) => {
                let action = *action;
                v_flex()
                    .gap_1()
                    .items_start()
                    .child(div().text_xs().text_color(theme.danger).child(tf(LANG, key, &[("msg", arg)])))
                    .children(action.map(|a| {
                        Button::new(("ai-fix", i)).xsmall().outline().label(fix_label(a)).on_click(cx.listener(move |_, _, _, cx| cx.emit(AssistantEvent::RunFix(a))))
                    }))
                    .into_any_element()
            }
        }
    }

    fn render_composer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if let Phase::Dead(_) = self.chat().phase {
            return h_flex()
                .p_3()
                .border_t_1()
                .border_color(theme.border)
                .justify_center()
                .child(Button::new("ai-restart").small().primary().label(if matches!(self.chat().items.last(), Some(Item::Notice("ai.chat_load_failed", ..))) { t(LANG, "chats.start_again") } else { t(LANG, "ai.restart") }).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Restart))))
                .into_any_element();
        }
        let busy = self.chat().phase == Phase::Busy;
        let chip = self.attachment.as_ref().filter(|_| self.attach_on).map(|a| {
            let mut extra = Vec::new();
            if a.unsaved {
                extra.push(t(LANG, "ai.unsaved"));
            }
            if let Some((from, to)) = a.selection {
                extra.push(tf(LANG, "ai.lines", &[("a", &from.to_string()), ("b", &to.to_string())]));
            }
            h_flex()
                .gap_1()
                .pl_2()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .text_xs()
                .text_color(theme.secondary_foreground)
                .child(format!("📎 {}", a.label))
                .children(extra.into_iter().map(|e| div().text_color(theme.muted_foreground).child(e)))
                .child(Button::new("ai-unattach").xsmall().ghost().label("✕").on_click(cx.listener(|this, _, _, cx| {
                    this.attach_on = false;
                    cx.notify();
                })))
        });
        // A round icon button: ↑ sends (yellow), ⏹ stops while Claude works (red).
        let can_send = self.chat().phase == Phase::Ready;
        let round = |id: &'static str, label: &'static str, bg: Hsla, fg: Hsla| {
            div().id(id).size(px(30.)).flex_none().rounded_full().flex().items_center().justify_center().bg(bg).text_color(fg).font_weight(FontWeight::BOLD).child(label)
        };
        let action = if busy {
            round("ai-stop", "⏹", theme.danger, white())
                .cursor_pointer()
                .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t(LANG, "ai.stop")).build(window, cx))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Stop)))
        } else {
            round("ai-send", "↑", theme.yellow, rgb(0x0b0b0b).into())
                .when(!can_send, |d| d.opacity(0.4))
                .when(can_send, |d| d.cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.send(window, cx))))
                .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t(LANG, "ai.send")).build(window, cx))
        };
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let matches = self.slash_matches(cx);
        let popup = (!matches.is_empty()).then(|| self.render_slash(&matches, cx));
        let field = div()
            .flex_1()
            .when(popup.is_some(), |d| {
                d.key_context(SLASH_CONTEXT)
                    .on_action(cx.listener(|this, _: &SlashUp, _, cx| this.slash_move(false, cx)))
                    .on_action(cx.listener(|this, _: &SlashDown, _, cx| this.slash_move(true, cx)))
                    .on_action(cx.listener(|this, _: &SlashAccept, window, cx| this.slash_accept(this.slash_sel, window, cx)))
                    .on_action(cx.listener(|this, _: &SlashRun, window, cx| {
                        this.slash_accept(this.slash_sel, window, cx);
                        this.send(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SlashClose, _, cx| {
                        this.slash_closed = true;
                        cx.notify();
                    }))
            })
            .capture_action(cx.listener(|this, _: &Paste, _, cx| {
                if this.paste_image(cx) {
                    cx.stop_propagation();
                }
            }))
            .child(Textarea::new(&self.input).small().appearance(false));
        let shots = (!self.images.is_empty()).then(|| {
            h_flex().gap_1().flex_wrap().children(self.images.iter().enumerate().map(|(i, _)| {
                h_flex()
                    .gap_1()
                    .pl_2()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.secondary_foreground)
                    .child(tf(LANG, "ai.screenshot", &[("n", &(i + 1).to_string())]))
                    .child(Button::new(("ai-unshot", i)).xsmall().ghost().label("✕").on_click(cx.listener(move |this, _, _, cx| {
                        if i < this.images.len() {
                            this.images.remove(i);
                        }
                        cx.notify();
                    })))
            }))
        });
        v_flex()
            .relative()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(theme.border)
            .children(popup)
            .children(chip.map(|c| h_flex().child(c)))
            .children(self.render_waiting(cx))
            .children(self.render_working(cx))
            .children(self.render_queued(cx))
            .children(shots)
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .p(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if focused { theme.yellow } else { theme.window_border })
                    .bg(theme.popover)
                    .child(field)
                    .child(action),
            )
            .into_any_element()
    }

    /// The `/` list: a panel floating above the composer, as wide as it, like T3's.
    fn render_slash(&self, matches: &[usize], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sel = self.slash_sel.min(matches.len() - 1);
        let rows = matches.iter().enumerate().map(|(row, &i)| {
            let c = &self.chat().commands[i];
            let (ns, leaf) = split_namespace(&c.name);
            h_flex()
                .id(("ai-slash", row))
                .h(px(SLASH_ROW_H))
                .flex_none()
                .px_2()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .when(row == sel, |r| r.bg(theme.list_active))
                .hover(|r| r.bg(theme.list_hover))
                .child(
                    h_flex()
                        .flex_none()
                        .font_family(theme.mono_font_family.clone())
                        .child(div().text_color(theme.muted_foreground).child(format!("/{ns}")))
                        .child(div().font_weight(FontWeight::BOLD).text_color(theme.foreground).child(leaf.to_string())),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(theme.muted_foreground).child(c.description.clone()))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.slash_sel != row {
                        this.slash_sel = row;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.slash_accept(row, window, cx)))
        });
        // The whole description of the highlighted row, when it is likely cut, in a card beside the list.
        // The panel sits at the window's right edge, so the card opens to its left.
        let full = &self.chat().commands[matches[sel]].description;
        let card = (full.chars().count() > SLASH_LONG_DESC).then(|| {
            div()
                .absolute()
                .bottom_0()
                .right_full()
                .mr_2()
                .w(px(280.))
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_md()
                .text_xs()
                .text_color(theme.foreground)
                .child(full.clone())
        });
        let visible = matches.len().min(SLASH_ROWS) as f32;
        deferred(
            div()
                .absolute()
                .left_2()
                .right_2()
                .bottom_full()
                .mb_1()
                .child(
                    div()
                        .id("ai-slash-list")
                        .occlude()
                        .p_1()
                        .h(px(visible * SLASH_ROW_H + 8.))
                        .overflow_y_scroll()
                        .track_scroll(&self.slash_scroll)
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .shadow_lg()
                        .children(rows),
                )
                .children(card),
        )
        .into_any_element()
    }
}

/// The copy button: a small icon in the top right of its bubble (`group`), shown on hover.
fn copy_button(id: impl Into<ElementId>, text: String, group: SharedString) -> impl IntoElement {
    div().absolute().top_1().right_1().opacity(0.).group_hover(group, |s| s.opacity(1.)).child(
        Button::new(id).xsmall().ghost().label("📋").tooltip(t(LANG, "ai.copy")).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }),
    )
}

/// ZeusCode's logo, for the screens before the chat.
fn logo() -> std::sync::Arc<Image> {
    static LOGO: std::sync::OnceLock<std::sync::Arc<Image>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| std::sync::Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../../assets/logo-256.png").to_vec()))).clone()
}

/// An assistant bubble: prose with **bold** and `code`, fenced code in mono, each with its Copiar.
fn render_assistant(i: usize, text: &str, theme: &Theme, plain: bool) -> AnyElement {
    let group: SharedString = format!("ai-asst-{i}").into();
    let mut col = v_flex().relative().group(group.clone()).gap_2().text_sm().text_color(theme.secondary_foreground);
    col = if plain {
        col.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child("Claude"))
    } else {
        col.max_w(relative(0.92)).px(px(12.)).py(px(10.)).rounded(px(10.)).bg(theme.popover).border_1().border_color(theme.border)
    };
    for (j, block) in parse_markdown(text).into_iter().enumerate() {
        col = col.child(match block {
            Block::Text(s, spans) => {
                let highlights: Vec<_> = spans
                    .into_iter()
                    .map(|(r, sp)| {
                        let style = match sp {
                            Span::Bold => HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(theme.foreground), ..Default::default() },
                            Span::Code => HighlightStyle { background_color: Some(theme.secondary), color: Some(theme.foreground), ..Default::default() },
                        };
                        (r, style)
                    })
                    .collect();
                div().child(StyledText::new(s).with_highlights(highlights)).into_any_element()
            }
            Block::Code(code) => {
                let code_group: SharedString = format!("ai-code-{i}-{j}").into();
                v_flex()
                    .relative()
                    .group(code_group.clone())
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .px_2()
                    .py_1()
                    .child(div().font_family(theme.mono_font_family.clone()).text_xs().text_color(theme.foreground).child(code.clone()))
                    .child(copy_button(("ai-copy-code", i * 1000 + j), code, code_group))
                    .into_any_element()
            }
        });
    }
    col.child(copy_button(("ai-copy-a", i), text.to_string(), group)).into_any_element()
}

impl Render for AssistantPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_turns();
        let theme = cx.theme().clone();
        let root = v_flex()
            .key_context("Assistant")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            .border_l_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" && this.reject_waiting(cx) {
                    cx.stop_propagation();
                }
            }))
            .child(self.render_header(cx));
        if let Some(screen) = self.render_setup(cx) {
            return root.child(screen);
        }
        let mut items: Vec<AnyElement> = (0..self.chat().items.len()).map(|i| self.render_item(i, cx)).collect();
        items.extend(self.render_mode_actions(cx));
        let banner = self.banner.as_ref().map(|b| {
            let adapter = matches!(b, ClaudeBanner::AdapterOutdated { .. });
            let (text, button) = match b {
                ClaudeBanner::Outdated { version } => (
                    format!("{} {}", tf(LANG, "ai.claude_outdated", &[("version", version)]), t(LANG, "ai.update_hint")),
                    t(LANG, "ai.update"),
                ),
                ClaudeBanner::AdapterOutdated { .. } => (t(LANG, "ai.adapter_outdated"), t(LANG, "ai.update_adapter")),
            };
            h_flex()
                .px_3()
                .py_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.warning.opacity(0.12))
                .child(div().flex_1().text_xs().text_color(theme.foreground).child(text))
                .child(Button::new("ai-banner").xsmall().outline().label(button).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(if adapter { AssistantEvent::UpdateAdapter } else { AssistantEvent::UpdateClaude })
                })))
                .when(!adapter, |h| {
                    h.child(Button::new("ai-banner-check").xsmall().ghost().label(t(LANG, "ai.check_again")).on_click(cx.listener(|_, _, _, cx| cx.emit(AssistantEvent::Retry))))
                })
        });
        root.children(banner).child(
            div()
                .id("ai-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(v_flex().p_3().gap_3().children(items)),
        )
        .children(self.render_worktree_bar(cx))
        .child(self.render_composer(window, cx))
    }
}

/// A message written while Claude was working.
#[derive(Clone, Default)]
pub struct Queued {
    pub text: String,
    pub attach: bool,
    pub images: Vec<(String, Vec<u8>)>,
}
