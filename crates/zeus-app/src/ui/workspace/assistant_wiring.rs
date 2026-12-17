//! The Asistente panel's side effects: the Claude Code process, its event drain, permission answers,
//! sending prompts, installing the adapter and reloading tabs after an edit. The panel only draws and
//! emits `AssistantEvent`s; everything it asks for happens here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use gpui_kit::component::input::RopeExt as _;
use zeus_agent::setup::{
    adapter_installed, adapter_outdated, claude_install_line, codex_command, find_codex_acp, claude_version, find_claude, find_node, install_args,
    installed_adapter_version, is_outdated, launch_command, tools_dir, ADAPTER_PACKAGE,
};
use zeus_agent::types::{AgentEvent, PermKind, PermissionAnswer, PermissionReply, PromptPart, SessionStart};
use zeus_agent::AgentHandle;

use super::*;
use crate::model::chat::{ChatDot, FixAction, Item, PermState, Phase};
use crate::model::chats::{AgentKind, ChatIndex};
use crate::model::sessions::{idle_to_close, make_room, LiveInfo};
use crate::ui::chat_list::ChatRow;
use crate::ui::git_panel::now_unix;
use gpui_kit::component::input::{InputEvent as TextEvent, InputState};
use crate::ui::assistant::{AssistantEvent, Attachment, ClaudeBanner, Setup};

/// Events are picked up this often (about 30 times a second).
const DRAIN_EVERY: Duration = Duration::from_millis(33);

/// What the background check found before starting the agent.
enum AgentCheck {
    NeedNode,
    NeedClaude,
    Install,
    /// The agent (or why it did not start) and what the top banner should say.
    Started(io::Result<(AgentHandle, std::sync::mpsc::Receiver<AgentEvent>)>, Option<ClaudeBanner>),
}

/// The banner for this Claude Code and adapter: an old Claude Code first, then an old adapter.
/// Blocking (`claude --version`): call it off the UI thread.
fn claude_banner(claude: &Path, tools: &Path) -> Option<ClaudeBanner> {
    if let Some(v) = claude_version(claude).filter(|v| is_outdated(*v)) {
        return Some(ClaudeBanner::Outdated { version: format!("{}.{}.{}", v.0, v.1, v.2) });
    }
    adapter_outdated(tools).then(|| ClaudeBanner::AdapterOutdated {
        installed: installed_adapter_version(tools).unwrap_or_default(),
        pinned: ADAPTER_PACKAGE.rsplit('@').next().unwrap_or_default().to_string(),
    })
}

/// Windows paths: the agent may report another case or slash style than the tree.
fn same_path(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    n(a) == n(b)
}

/// `npm install --prefix "<tools>" <package>`: the prefix is quoted (user folders can have spaces).
fn install_line(tools: &Path) -> String {
    let parts: Vec<String> = install_args(tools)
        .iter()
        .map(|a| if Path::new(a) == tools { format!("\"{}\"", a.to_string_lossy()) } else { a.to_string_lossy().into_owned() })
        .collect();
    format!("npm {}", parts.join(" "))
}

/// `shutdown` blocks up to ~3 s: never on the UI thread.
fn stop_in_background(agent: AgentHandle) {
    std::thread::spawn(move || agent.shutdown());
}

/// How often quiet chats are looked for.
const IDLE_CHECK_EVERY: Duration = Duration::from_secs(30);

/// A chat with a Claude Code process, or one starting (`handle` still `None`).
pub(crate) struct LiveChat {
    handle: Option<AgentHandle>,
    rx: Option<std::sync::mpsc::Receiver<AgentEvent>>,
    /// The start it belongs to (see `Workspace::agent_gen`).
    gen: u64,
    /// Open permission questions by tool id; dropping one answers it `Cancelled`.
    replies: HashMap<String, PermissionReply>,
    last_activity: u64,
    /// The session id of a chat with no message yet: saved with the first message.
    pending_session: Option<String>,
}

impl LiveChat {
    fn stop(self) {
        if let Some(h) = self.handle {
            stop_in_background(h);
        }
    }
}

impl Workspace {
    /// Ctrl+L, Ver → Asistente, the palette and ✨ IA: shows or hides the panel.
    pub(super) fn toggle_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant_open = !self.assistant_open;
        if self.assistant_open {
            self.assistant.update(cx, |p, cx| p.focus_input(window, cx));
            self.ensure_active_chat(window, cx);
            self.ensure_agent(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn on_toggle_assistant(&mut self, _: &ToggleAssistant, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_assistant(window, cx);
    }

    pub(super) fn on_assistant_event(&mut self, ev: &AssistantEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            AssistantEvent::Send { text, attach, images } => self.assistant_send(text.clone(), *attach, images.clone(), false, window, cx),
            AssistantEvent::Steer { text, attach, images } => self.assistant_steer(text.clone(), *attach, images.clone(), window, cx),
            AssistantEvent::Stop => self.assistant_stop(cx),
            // ✕ only hides the panel: the agent keeps working.
            AssistantEvent::Close => {
                self.assistant_open = false;
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            // `save_first` is what the card showed; the dirty state is read again at the click.
            AssistantEvent::Answer { tool_id, option_id, .. } => self.answer_permission(tool_id, option_id.clone(), cx),
            AssistantEvent::Install => self.install_adapter(window, cx),
            AssistantEvent::InstallClaude | AssistantEvent::RunFix(FixAction::InstallClaude) => {
                self.type_in_terminal(claude_install_line(), window, cx)
            }
            AssistantEvent::UpdateClaude | AssistantEvent::RunFix(FixAction::UpdateClaude) => {
                self.type_in_terminal("claude update", window, cx)
            }
            AssistantEvent::UpdateAdapter | AssistantEvent::RunFix(FixAction::UpdateAdapter) => self.update_adapter(window, cx),
            AssistantEvent::OpenLogin | AssistantEvent::RunFix(FixAction::Login) => self.type_in_terminal("claude", window, cx),
            AssistantEvent::RunFix(FixAction::Retry) => {
                if !self.resend_last(cx) {
                    self.check_again(window, cx);
                }
            }
            AssistantEvent::Retry => self.check_again(window, cx),
            AssistantEvent::OpenBigDiff { tool_id } => self.open_big_diff(tool_id, window, cx),
            AssistantEvent::ViewWorktree => self.view_worktree(window, cx),
            AssistantEvent::Rewind { hash } => self.ask_rewind(hash.clone(), window, cx),
            AssistantEvent::NewChat => self.new_chat(window, cx),
            AssistantEvent::SetAiMode(mode) => self.set_ai_mode(*mode, cx),
            AssistantEvent::SetModel(id) => {
                if let Some(agent) = self.active_live().and_then(|l| l.handle.as_ref()) {
                    agent.set_model(id);
                }
            }
            AssistantEvent::DownloadNode => self.open_components(vec![crate::model::components::Component::Node], window, cx),
            AssistantEvent::MergeWorktree => self.merge_worktree(window, cx),
            AssistantEvent::DiscardWorktree => self.ask_discard_worktree(window, cx),
            // Reiniciar: the same chat connects again; a chat with a session gets its history back.
            AssistantEvent::Restart => {
                self.drop_active_agent();
                // Its session is gone from Claude Code: start this chat over, same title.
                let lost = matches!(self.assistant.read(cx).chat().items.last(), Some(Item::Notice("ai.chat_load_failed", ..)));
                if lost {
                    if let Some(meta) = self.assistant_active_id.clone().and_then(|id| self.chats.get_mut(&id)) {
                        meta.session_id = None;
                    }
                    self.save_chats(cx);
                    self.assistant.update(cx, |p, cx| p.reset_chat(cx));
                }
                self.ensure_agent(window, cx);
            }
        }
    }

    /// Opens ZeusCode's terminal and types `line` there: the user reads it and presses Enter.
    fn type_in_terminal(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_terminal(window, cx);
        self.terminals[self.active_term].update(cx, |t, cx| t.type_text(line, cx));
    }

    /// Revisar de nuevo: re-reads PATH (Claude Code may have just been installed), then connects again.
    /// After Node was downloaded: connect again (PATH now has it).
    pub(super) fn recheck_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.check_again(window, cx);
    }

    fn check_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        zeus_core::job::refresh_path();
        self.drop_active_agent();
        self.assistant.update(cx, |p, cx| {
            p.set_claude_banner(None, cx);
            p.chat_mut().phase = Phase::Connecting;
            cx.notify();
        });
        self.ensure_agent(window, cx);
    }

    /// Reintentar under a network error: sends the last message again if the agent is there and idle.
    /// The text box is left as it is. `false`: nothing was sent.
    fn resend_last(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(agent) = self.active_live().and_then(|l| l.handle.as_ref()) else { return false };
        let chat = self.assistant.read(cx).chat();
        if chat.phase != Phase::Ready {
            return false;
        }
        let Some(text) = chat.items.iter().rev().find_map(|i| match i {
            Item::User(t) => Some(t.clone()),
            _ => None,
        }) else {
            return false;
        };
        agent.prompt(vec![PromptPart::Text(text.clone())]);
        self.assistant.update(cx, |p, cx| {
            p.chat_mut().user_sent(&text);
            p.after_batch(cx);
        });
        true
    }

    /// Actualizar conector: the agent stops, the pinned adapter is installed over the old one (nothing
    /// is deleted first, so a failed install leaves the old one working), then it connects again.
    fn update_adapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.program_alive() {
            window.push_notification(t(LANG, "ai.busy"), cx);
            return;
        }
        self.stop_all_agents();
        self.assistant.update(cx, |p, cx| p.set_claude_banner(None, cx));
        self.install_adapter(window, cx);
    }

    /// The live entry of the chat on screen.
    fn active_live(&self) -> Option<&LiveChat> {
        let id = self.assistant_active_id.as_ref()?;
        self.live.get(id)
    }

    fn active_live_mut(&mut self) -> Option<&mut LiveChat> {
        let id = self.assistant_active_id.clone()?;
        self.live.get_mut(&id)
    }

    /// Ends the open chat's agent (off the UI thread); its open questions become `Cancelled`.
    pub(super) fn drop_active_agent(&mut self) {
        if let Some(id) = self.assistant_active_id.clone() {
            if let Some(l) = self.live.remove(&id) {
                l.stop();
            }
        }
    }

    /// Every chat's agent ends (folder change, quit), off the UI thread.
    pub(super) fn stop_all_agents(&mut self) {
        for (_, l) in self.live.drain() {
            l.stop();
        }
    }

    /// Saves the chat index off the UI thread.
    pub(super) fn save_chats(&self, cx: &mut Context<Self>) {
        // Not read from disk yet: saving now would write an empty list over the real one.
        let Some(root) = self.root.clone().filter(|_| self.chats_loaded()) else { return };
        let index = self.chats.clone();
        cx.background_executor().spawn(async move { index.save(&settings_dir(), &root) }).detach();
    }

    /// New folder: the old chats and their agents go away and the folder's chat list is read
    /// (off the UI thread); an open panel shows its last chat.
    pub(super) fn assistant_folder_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_all_agents();
        self.chat_copies.clear();
        self.copy_hints.clear();
        self.big_diff = None;
        self.assistant_active_id = None;
        self.renaming = None;
        self.chats = ChatIndex::default();
        self.assistant.update(cx, |p, cx| p.clear_chats(window, cx));
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let r = root.clone();
            let (index, codex) = cx
                .background_executor()
                .spawn(async move { (ChatIndex::load(&settings_dir(), &r), find_codex_acp().is_some()) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.root.as_ref() != Some(&root) {
                    return; // another folder was opened meanwhile
                }
                this.chats = index;
                this.codex_found = codex;
                this.refresh_copies(window, cx);
                if this.assistant_open {
                    this.ensure_active_chat(window, cx);
                    this.ensure_agent(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The folder's chat list was read (`ChatIndex::load` always sets `project`).
    fn chats_loaded(&self) -> bool {
        !self.chats.project.is_empty()
    }

    /// The panel needs a chat on screen: the last one open, else the newest, else a new one.
    pub(super) fn ensure_active_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_none() || !self.chats_loaded() || self.assistant_active_id.as_ref().is_some_and(|id| self.chats.get(id).is_some()) {
            return;
        }
        let pick = self
            .chats
            .last_open
            .clone()
            .filter(|id| self.chats.get(id).is_some())
            .or_else(|| self.chats.chats.first().map(|c| c.id.clone()));
        let id = match pick {
            Some(id) => id,
            None => {
                let id = self.chats.create(AgentKind::Claude, now_unix());
                self.save_chats(cx);
                id
            }
        };
        self.show_chat(&id, window, cx);
    }

    /// Shows chat `id` in the panel (it does not start its agent).
    fn show_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.chats.get(id).map(|c| c.title.clone()).unwrap_or_default();
        if self.assistant_active_id.as_deref() != Some(id) {
            self.big_diff = None; // it belongs to the chat that was on screen
        }
        self.assistant_active_id = Some(id.to_string());
        let mode = self.chat_mode(id);
        self.assistant.update(cx, |p, cx| {
            p.set_ai_mode(id, mode, cx);
            p.show_chat(id, &title, window, cx);
        });
        self.sync_worktree_bar(cx);
        if self.chats.last_open.as_deref() != Some(id) {
            self.chats.last_open = Some(id.to_string());
            self.save_chats(cx);
        }
    }

    /// A click in the list: the chat opens in the panel and connects (a chat with history loads it).
    pub(crate) fn open_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.chats.get(id).is_none() {
            return;
        }
        self.assistant_open = true;
        self.show_chat(id, window, cx);
        self.assistant.update(cx, |p, cx| p.focus_input(window, cx));
        self.ensure_agent(window, cx);
        cx.notify();
    }

    /// ＋ Nuevo: an empty Claude chat, first in the list.
    pub(crate) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_chat_with(AgentKind::Claude, window, cx);
    }

    /// An empty chat with that agent (Codex only appears when `codex-acp` is installed).
    pub(crate) fn new_chat_with(&mut self, agent: AgentKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_none() || !self.chats_loaded() {
            return;
        }
        let id = self.chats.create(agent, now_unix());
        self.save_chats(cx);
        self.open_chat(&id, window, cx);
    }

    /// Renombrar: the row becomes a text box; Enter keeps the name, Esc or an empty name cancels.
    pub(crate) fn start_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.chats.get(id).map(|c| c.title.clone()) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(old));
        let chat_id = id.to_string();
        let sub = cx.subscribe_in(&input, window, move |this, input, ev: &TextEvent, _, cx| match ev {
            TextEvent::PressEnter { .. } => {
                let name = input.read(cx).value().trim().to_string();
                if !name.is_empty() {
                    this.chats.rename(&chat_id, &name);
                    this.save_chats(cx);
                    if this.assistant_active_id.as_deref() == Some(chat_id.as_str()) {
                        this.assistant.update(cx, |p, cx| p.set_title(&name, cx));
                    }
                }
                this.renaming = None;
                cx.notify();
            }
            TextEvent::Blur => {
                this.renaming = None;
                cx.notify();
            }
            _ => {}
        });
        self._overlay_subs.insert("chat-rename", sub);
        input.update(cx, |i, cx| i.focus(window, cx));
        self.renaming = Some((id.to_string(), input));
        cx.notify();
    }

    /// Borrar: asks first; then its agent stops and it leaves the list.
    pub(crate) fn ask_delete_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(meta) = self.chats.get(id) else { return };
        let title = if meta.title.is_empty() { t(LANG, "chats.untitled") } else { meta.title.clone() };
        let view = cx.entity().downgrade();
        let chat_id = id.to_string();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (view, chat_id) = (view.clone(), chat_id.clone());
            dialog
                .title(t(LANG, "chats.delete_title"))
                .description(tf(LANG, "chats.delete_confirm", &[("title", &title)]))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("chat-del-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("chat-del-ok").danger().label(t(LANG, "chats.delete")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let _ = view.update(cx, |this, cx| this.delete_chat(&chat_id, window, cx));
                        })),
                )
        });
    }

    fn delete_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(l) = self.live.remove(id) {
            l.stop();
        }
        self.chats.remove(id);
        self.save_chats(cx);
        self.assistant.update(cx, |p, cx| p.remove_chat(id, cx));
        if self.assistant_active_id.as_deref() == Some(id) {
            self.assistant_active_id = None;
            if self.assistant_open {
                self.ensure_active_chat(window, cx);
                self.ensure_agent(window, cx);
            }
        }
        cx.notify();
    }

    /// The rows of the "💬 Chats" list.
    pub(super) fn chat_rows(&self, cx: &App) -> Vec<ChatRow> {
        let panel = self.assistant.read(cx);
        self.chats
            .chats
            .iter()
            .map(|c| ChatRow {
                id: c.id.clone(),
                title: c.title.clone(),
                dot: panel.dot(&c.id),
                agent: c.agent,
                copy: self.copy_branch(&c.id),
                active: self.assistant_open && self.assistant_active_id.as_deref() == Some(c.id.as_str()),
            })
            .collect()
    }

    fn live_infos(&self, cx: &App) -> Vec<LiveInfo> {
        let panel = self.assistant.read(cx);
        self.live.iter().map(|(id, l)| LiveInfo { id: id.clone(), dot: panel.dot(id), last_activity: l.last_activity }).collect()
    }

    /// Every 30 s the chats quiet for 10 minutes stop their process (never the one on screen,
    /// never one working or waiting for you). Their conversation stays; opening them loads it again.
    fn start_idle_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.idle_loop {
            return;
        }
        self.idle_loop = true;
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(IDLE_CHECK_EVERY).await;
            let go = this.update(cx, |this, cx| {
                let shown = this.assistant_open.then(|| this.assistant_active_id.clone()).flatten();
                let infos: Vec<LiveInfo> = this.live_infos(cx).into_iter().filter(|l| Some(&l.id) != shown.as_ref()).collect();
                for id in idle_to_close(&infos, now_unix()) {
                    if let Some(l) = this.live.remove(&id) {
                        l.stop();
                    }
                }
                cx.notify();
            });
            if go.is_err() {
                break;
            }
        })
        .detach();
    }

    /// Starts Claude Code for the chat on screen, or shows what is missing (Node.js, the adapter).
    /// A chat with a session id loads it (its history is replayed). The file checks and the process
    /// start run off the UI thread.
    pub(super) fn ensure_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.assistant.update(cx, |p, cx| p.set_setup(Setup::NoFolder, cx));
            return;
        };
        let Some(id) = self.assistant_active_id.clone() else { return };
        if self.live.contains_key(&id) {
            return;
        }
        match make_room(&self.live_infos(cx), &id) {
            Err(()) => {
                self.assistant.update(cx, |p, cx| {
                    let chat = p.chat_mut();
                    chat.phase = Phase::Dead(String::new());
                    chat.items.push(Item::Notice("chats.no_room", String::new(), None));
                    p.after_batch(cx);
                });
                return;
            }
            Ok(Some(evict)) => {
                if let Some(l) = self.live.remove(&evict) {
                    l.stop();
                }
            }
            Ok(None) => {}
        }
        self.start_idle_loop(window, cx);
        let session = self.chats.get(&id).and_then(|c| c.session_id.clone());
        let kind = self.chats.get(&id).map_or(AgentKind::Claude, |c| c.agent);
        let start = match session {
            Some(sid) => {
                // The whole history comes back from Claude Code: start from an empty chat.
                self.assistant.update(cx, |p, cx| {
                    p.reset_chat(cx);
                    p.chat_mut().begin_replay();
                });
                SessionStart::Load(sid)
            }
            None => SessionStart::New,
        };
        self.agent_gen = self.agent_gen.wrapping_add(1);
        let gen = self.agent_gen;
        self.live.insert(id.clone(), LiveChat { handle: None, rx: None, gen, replies: HashMap::new(), last_activity: now_unix(), pending_session: None });
        let tools = tools_dir(&local_app_data());
        cx.spawn_in(window, async move |this, cx| {
            let t = tools.clone();
            let check = cx
                .background_executor()
                .spawn(async move {
                    if kind == AgentKind::Codex {
                        // Architecture only: an installed codex-acp, no setup screens and no banner.
                        let started = match find_codex_acp() {
                            Some(bin) => AgentHandle::start(codex_command(&bin, &root), start),
                            None => Err(io::Error::new(io::ErrorKind::NotFound, "codex-acp")),
                        };
                        return AgentCheck::Started(started, None);
                    }
                    let Some(node) = find_node() else { return AgentCheck::NeedNode };
                    // Without the installed Claude Code there is no fallback: the adapter's bundled
                    // copy is outdated and fails with errors the user cannot fix.
                    let Some(claude) = find_claude() else { return AgentCheck::NeedClaude };
                    if !adapter_installed(&t) {
                        return AgentCheck::Install;
                    }
                    let banner = claude_banner(&claude, &t);
                    AgentCheck::Started(AgentHandle::start(launch_command(&node, &t, &root, Some(&claude)), start), banner)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| this.agent_checked(&id, gen, &tools, check, window, cx));
        })
        .detach();
    }

    fn is_current(&self, id: &str, gen: u64) -> bool {
        self.live.get(id).is_some_and(|l| l.gen == gen)
    }

    fn agent_checked(&mut self, id: &str, gen: u64, tools: &Path, check: AgentCheck, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_current(id, gen) {
            // The folder changed, or the chat restarted or was deleted meanwhile: not wanted.
            if let AgentCheck::Started(Ok((agent, _)), _) = check {
                stop_in_background(agent);
            }
            return;
        }
        let setup = match check {
            AgentCheck::NeedNode => Setup::NeedNode,
            AgentCheck::NeedClaude => Setup::NeedClaude { command: claude_install_line().to_string() },
            AgentCheck::Install => Setup::Install { command: install_line(tools) },
            AgentCheck::Started(result, banner) => {
                self.assistant.update(cx, |p, cx| p.set_claude_banner(banner, cx));
                self.agent_started(id, gen, result, window, cx)
            }
        };
        if setup != Setup::Chat {
            self.live.remove(id);
            self.assistant.update(cx, |p, _| p.chat_by_id_mut(id).end_replay());
        }
        self.assistant.update(cx, |p, cx| p.set_setup(setup, cx));
        cx.notify();
    }

    fn agent_started(
        &mut self,
        id: &str,
        gen: u64,
        result: io::Result<(AgentHandle, std::sync::mpsc::Receiver<AgentEvent>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Setup {
        match result {
            Ok((agent, rx)) => {
                if let Some(l) = self.live.get_mut(id) {
                    l.handle = Some(agent);
                    l.rx = Some(rx);
                }
                self.start_agent_drain(id.to_string(), gen, window, cx);
            }
            Err(e) => {
                self.live.remove(id);
                self.assistant.update(cx, |p, cx| {
                    let chat = p.chat_by_id_mut(id);
                    chat.end_replay();
                    chat.apply(AgentEvent::Died(e.to_string()));
                    p.after_batch(cx);
                });
            }
        }
        Setup::Chat
    }

    /// Picks up one chat's events every 33 ms; ends when its agent is gone or replaced.
    fn start_agent_drain(&mut self, id: String, gen: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(DRAIN_EVERY).await;
            let go = this.update_in(cx, |this, window, cx| this.drain_agent(&id, gen, window, cx)).unwrap_or(false);
            if !go {
                break;
            }
        })
        .detach();
    }

    /// Applies one batch of a chat's events: one repaint per batch, never per event. `false` stops the loop.
    fn drain_agent(&mut self, id: &str, gen: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_current(id, gen) {
            return false;
        }
        let Some(rx) = self.live.get(id).and_then(|l| l.rx.as_ref()) else { return false };
        let mut batch = Vec::new();
        let gone = loop {
            match rx.try_recv() {
                Ok(ev) => batch.push(ev),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let on_screen = self.assistant_open && self.assistant_active_id.as_deref() == Some(id);
        if !batch.is_empty() {
            let mut replies = Vec::new();
            let mut edited: Vec<PathBuf> = Vec::new();
            let mut session = None;
            let mut entered = false;
            let mut reset: Option<Option<String>> = None;
            let mut became_ready = false;
            let mut asked: Vec<String> = Vec::new();
            let turn_ended = batch.iter().any(|e| matches!(e, AgentEvent::TurnEnded(_)));
            let steer_refused = batch.iter().any(|e| matches!(e, AgentEvent::Steered(false)));
            let (before, after, hint) = self.assistant.update(cx, |p, cx| {
                let before = p.dot(id);
                for ev in batch {
                    let chat = p.chat_by_id_mut(id);
                    match ev {
                        AgentEvent::SessionStarted(sid) => session = Some(sid),
                        AgentEvent::Models { current, options } => p.set_models(id, current, options, cx),
                        AgentEvent::Usage { used, size } => p.set_usage(id, used, size, cx),
                        AgentEvent::Steered(ok) => p.steered(id, ok, cx),
                        AgentEvent::TurnEnded(reason) => {
                            // The usage limit says when it resets: keep it in the status bar.
                            reset = match &reason {
                                zeus_agent::types::StopReason::Other(m) => crate::model::chat::limit_reset(m).map(Some),
                                _ => Some(None),
                            };
                            let applied = chat.apply(AgentEvent::TurnEnded(reason));
                            replies.extend(applied.reply);
                        }
                        AgentEvent::Ready if chat.replaying() => {
                            chat.end_replay();
                            chat.apply(AgentEvent::Ready);
                            became_ready = true;
                        }
                        AgentEvent::Ready => {
                            chat.apply(AgentEvent::Ready);
                            became_ready = true;
                        }
                        AgentEvent::Permission { tool, options, reply } => {
                            asked.push(tool.id.clone());
                            let applied = chat.apply(AgentEvent::Permission { tool, options, reply });
                            replies.extend(applied.reply);
                        }
                        ev => {
                            let applied = chat.apply(ev);
                            entered |= applied.entered_worktree;
                            replies.extend(applied.reply);
                            if let Some(tool) = applied.completed_edit {
                                edited.extend(chat.edited_paths(&tool));
                            }
                        }
                    }
                }
                p.after_batch(cx);
                (before, p.dot(id), p.chat_by_id_mut(id).worktree_hint())
            });
            self.detect_copy(id, hint, entered, window, cx);
            if let Some(r) = reset {
                self.limit_reset = r;
            }
            if turn_ended {
                self.bug_answered(id, cx);
            }
            // What could not join the turn goes out once it ended (only on the chat on screen).
            let idle = self.assistant.read(cx).chat_by_id(id).is_some_and(|c| c.phase == crate::model::chat::Phase::Ready);
            if (turn_ended || steer_refused) && idle {
                if self.assistant_active_id.as_deref() == Some(id) {
                    let chat = id.to_string();
                    if let Some(q) = self.assistant.update(cx, |p, cx| p.take_queued(&chat, cx)) {
                        self.assistant_send(q.text, q.attach, q.images, true, window, cx);
                    }
                }
            }
            if turn_ended && self.chat_copies.contains_key(id) {
                self.refresh_copies(window, cx); // the bar's "N archivos cambiados"
            }
            if let Some(l) = self.live.get_mut(id) {
                l.replies.extend(replies);
                l.last_activity = now_unix();
            }
            let mode = self.chat_mode(id);
            if became_ready && mode.acp_mode() != "default" {
                if let Some(agent) = self.live.get(id).and_then(|l| l.handle.as_ref()) {
                    agent.set_mode(mode.acp_mode());
                }
            }
            // 🎓 Pistas: the AI does not write for you — every write or command request is refused.
            if mode == crate::model::modes::AiMode::Pistas && !asked.is_empty() {
                for tool in asked {
                    self.answer_permission_in(id, &tool, None, cx);
                }
                self.assistant.update(cx, |p, cx| {
                    p.chat_by_id_mut(id).items.push(Item::Notice("mode.pistas_blocked", String::new(), None));
                    p.after_batch(cx);
                });
            }
            if let Some(sid) = session {
                let sent = self.assistant.read(cx).chat_by_id(id).is_some_and(|c| c.items.iter().any(|i| matches!(i, Item::User(_))));
                if self.chats.record_session(id, &sid, sent) {
                    self.save_chats(cx);
                } else if !sent {
                    if let Some(l) = self.live.get_mut(id) {
                        l.pending_session = Some(sid);
                    }
                }
            }
            // A chat not on screen asks for something: say so, with its title.
            if after == ChatDot::NeedsYou && before != ChatDot::NeedsYou && !on_screen {
                let title = self.chats.get(id).map(|c| c.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| t(LANG, "chats.untitled"));
                window.push_notification(tf(LANG, "chats.needs_you_notice", &[("title", &title)]), cx);
            }
            if !edited.is_empty() {
                self.reload_after_agent_edit(edited, window, cx);
            }
            cx.notify();
        }
        if gone {
            // The client thread ended (login needed, the agent died, the session could not load):
            // Retry / Reiniciar start a new one. The chat must not stay Ready or Busy without an agent.
            if let Some(l) = self.live.remove(id) {
                l.stop();
            }
            zeus_core::log::line("agente: el proceso de Claude Code terminó");
            // A chat that never had a message cannot be loaded (Claude Code saved nothing): drop
            // the bad id and start it fresh, without an error. Chats saved before this fix had one.
            let unused = self.chats.get(id).is_some_and(|c| c.title.is_empty() && c.session_id.is_some());
            let load_failed = matches!(self.assistant.read(cx).chat_by_id(id).and_then(|c| c.items.last()), Some(Item::Notice("ai.chat_load_failed", ..)));
            if unused && load_failed {
                if let Some(m) = self.chats.get_mut(id) {
                    m.session_id = None;
                }
                self.save_chats(cx);
                self.assistant.update(cx, |p, cx| {
                    *p.chat_by_id_mut(id) = crate::model::chat::Chat::default();
                    cx.notify();
                });
                if self.assistant_active_id.as_deref() == Some(id) {
                    self.assistant.update(cx, |p, cx| p.reset_chat(cx));
                    self.ensure_agent(window, cx);
                }
                cx.notify();
                return false;
            }
            self.assistant.update(cx, |p, cx| {
                let chat = p.chat_by_id_mut(id);
                chat.end_replay();
                chat.agent_gone(&t(LANG, "ai.agent_ended"));
                p.after_batch(cx);
            });
            cx.notify();
            return false;
        }
        true
    }

    /// Clean open tabs of the edited files reload from disk (dirty ones keep the user's text);
    /// the tree and Git refresh. The focus stays where the user has it.
    fn reload_after_agent_edit(&mut self, edited: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let targets: Vec<PathBuf> = self
            .tabs
            .tabs()
            .iter()
            .filter(|t| !t.dirty && edited.iter().any(|e| same_path(e, &t.path)))
            .map(|t| t.path.clone())
            .collect();
        self.git.update(cx, |g, cx| g.refresh(cx));
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (texts, items) = cx
                .background_executor()
                .spawn(async move {
                    let texts: HashMap<PathBuf, String> =
                        targets.into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect();
                    (texts, root.map(|r| scan(&r, MAX_TREE_ENTRIES)))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.tabs.refresh_saved(|p| texts.get(p).cloned()) {
                    let focused = window.focused(cx);
                    this.show_active_tab(window, cx);
                    if let Some(f) = focused {
                        f.focus(window, cx);
                    }
                }
                if let Some(nodes) = items {
                    let items = to_tree_items(&nodes);
                    this.tree_state.update(cx, |state, cx| state.set_items(items, cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The user's message, plus the attached file or selection, goes to the agent. Only then is the
    /// text box emptied. With no agent the text stays, a notice says so and Reiniciar chat shows.
    /// A message written while Claude works goes into the running turn (`Steered` answers).
    fn assistant_steer(&mut self, text: String, attach: bool, images: Vec<(String, Vec<u8>)>, _window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = vec![PromptPart::Text(text)];
        parts.extend(images.into_iter().map(|(mime, png)| PromptPart::Image { mime, png }));
        if attach {
            parts.extend(self.attachment_part(cx));
        }
        let id = self.assistant_active_id.clone();
        match self.active_live_mut().and_then(|l| l.handle.as_ref()) {
            Some(agent) => agent.steer(parts),
            // No agent: it waits like an old adapter's refusal would make it.
            None => {
                if let Some(id) = id {
                    self.assistant.update(cx, |p, cx| p.steered(&id, false, cx));
                }
            }
        }
    }

    /// `queued`: the message waited for the turn to end, so the text box (maybe being typed in) stays.
    fn assistant_send(&mut self, text: String, attach: bool, images: Vec<(String, Vec<u8>)>, queued: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_live().and_then(|l| l.handle.as_ref()).is_none() {
            self.assistant.update(cx, |p, cx| {
                p.chat_mut().not_connected();
                p.after_batch(cx);
            });
            cx.notify();
            return;
        }
        let shots = images.len();
        let mode = self.assistant_active_id.as_deref().map(|id| self.chat_mode(id)).unwrap_or_default();
        let mut parts: Vec<PromptPart> = crate::model::modes::instructions(mode).map(|r| PromptPart::Text(r.to_string())).into_iter().collect();
        parts.push(PromptPart::Text(text.clone()));
        parts.extend(images.into_iter().map(|(mime, png)| PromptPart::Image { mime, png }));
        if attach {
            parts.extend(self.attachment_part(cx));
        }
        // The bubble says how many screenshots went with the message.
        let text = if shots == 0 { text } else { format!("{text}\n{}", tf(LANG, "ai.screenshots_sent", &[("n", &shots.to_string())])).trim().to_string() };
        let mut pending = None;
        // In a git project a checkpoint of the files is taken first (off the UI thread), then the
        // prompt goes out: "↶ Volver a antes de este mensaje" can undo what the agent does.
        let in_git = self.git.read(cx).branch().is_some();
        if let Some(l) = self.active_live_mut() {
            l.last_activity = now_unix();
            if !in_git {
                if let Some(agent) = l.handle.as_ref() {
                    agent.prompt(parts.clone());
                }
            }
            pending = l.pending_session.take();
        }
        if let (true, Some(root), Some(id)) = (in_git, self.root.clone(), self.assistant_active_id.clone()) {
            let user_index = self.assistant.read(cx).chat().items.len(); // the bubble pushed below
            cx.spawn_in(window, async move |this, cx| {
                let cp = cx.background_executor().spawn(async move { zeus_git::checkpoint(&SystemRunner::default(), &root).ok() }).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(agent) = this.live.get(&id).and_then(|l| l.handle.as_ref()) {
                        agent.prompt(parts);
                    }
                    if let Some(hash) = cp {
                        this.assistant.update(cx, |p, cx| p.set_rewind_point(&id, user_index, hash, cx));
                    }
                });
            })
            .detach();
        }
        if let (Some(id), Some(sid)) = (self.assistant_active_id.clone(), pending) {
            self.chats.record_session(&id, &sid, true);
        }
        // The first message names the chat, and it moves to the top of the list.
        if let Some(id) = self.assistant_active_id.clone() {
            self.chats.title_if_new(&id, &text);
            self.chats.touch(&id, now_unix());
            let title = self.chats.get(&id).map(|c| c.title.clone()).unwrap_or_default();
            self.save_chats(cx);
            self.assistant.update(cx, |p, cx| p.set_title(&title, cx));
        }
        self.assistant.update(cx, |p, cx| {
            p.chat_mut().user_sent(&text);
            if !queued {
                p.clear_input(window, cx);
            }
            p.after_batch(cx);
        });
    }

    /// The AI mode of a chat (from the index).
    pub(super) fn chat_mode(&self, id: &str) -> crate::model::modes::AiMode {
        self.chats.get(id).and_then(|c| c.mode.as_deref()).and_then(crate::model::modes::AiMode::from_id).unwrap_or_default()
    }

    /// 2-C: the open chat changes mode: saved with the chat, and Claude Code's own mode follows
    /// (Pistas = its "plan" mode, which cannot edit files).
    fn set_ai_mode(&mut self, mode: crate::model::modes::AiMode, cx: &mut Context<Self>) {
        let Some(id) = self.assistant_active_id.clone() else { return };
        if let Some(m) = self.chats.get_mut(&id) {
            m.mode = Some(mode.id().to_string());
        }
        self.save_chats(cx);
        if let Some(agent) = self.live.get(&id).and_then(|l| l.handle.as_ref()) {
            agent.set_mode(mode.acp_mode());
        }
        self.assistant.update(cx, |p, cx| p.set_ai_mode(&id, mode, cx));
        cx.notify();
    }

    /// "↶ Volver a antes de este mensaje": asks first, then puts the files back as they were.
    fn ask_rewind(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (view, hash) = (view.clone(), hash.clone());
            dialog
                .title(t(LANG, "rewind.title"))
                .description(t(LANG, "rewind.confirm"))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("rw-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("rw-ok").danger().label(t(LANG, "rewind.do")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let hash = hash.clone();
                            let _ = view.update(cx, |this, cx| this.rewind(hash, window, cx));
                        })),
                )
        });
    }

    fn rewind(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { zeus_git::restore_checkpoint(&SystemRunner::default(), &root, &hash) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        this.git.update(cx, |g, cx| g.refresh(cx));
                        this.reload_from_disk(window, cx);
                        window.push_notification(t(LANG, "rewind.done"), cx);
                    }
                    Err(e) => window.push_notification(e.message(LANG), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The selection if there is one; otherwise the active file (with its editor text when unsaved).
    fn attachment_part(&self, cx: &App) -> Option<PromptPart> {
        let tab = self.tabs.active()?;
        let editor = self.editor.read(cx);
        let path = tab.path.clone();
        if let Some((first_line, last_line)) = self.editor_selection_lines(cx) {
            return Some(PromptPart::Selection { path, first_line, last_line, text: editor.selected_text().to_string() });
        }
        let unsaved_text = tab.dirty.then(|| editor.text().to_string());
        Some(PromptPart::File { path, unsaved_text })
    }

    /// First and last selected line (1-based), or `None` with no selection.
    fn editor_selection_lines(&self, cx: &App) -> Option<(u32, u32)> {
        let editor = self.editor.read(cx);
        let r = editor.selected_range();
        if r.is_empty() {
            return None;
        }
        let rope = editor.text();
        let first = rope.offset_to_point(r.start).row as u32 + 1;
        // A selection ending at the start of a line does not include that line.
        let last = rope.offset_to_point(r.end.saturating_sub(1).max(r.start)).row as u32 + 1;
        Some((first, last))
    }

    /// Detener: the turn is cancelled and every open question is answered `Cancelled`.
    fn assistant_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(l) = self.active_live_mut() {
            if let Some(agent) = l.handle.as_ref() {
                agent.cancel();
            }
            l.replies.clear();
        }
        self.assistant.update(cx, |p, cx| {
            p.chat_mut().cancel_waiting();
            cx.notify();
        });
    }

    /// Aceptar / Guardar y aceptar / Permitir siempre / Rechazar on a permission card.
    /// The target's dirty state is read now, at the click: an unsaved target is saved first, and a
    /// failed save turns the answer into a reject.
    fn answer_permission(&mut self, tool_id: &str, option_id: Option<String>, cx: &mut Context<Self>) {
        if let Some(chat) = self.assistant_active_id.clone() {
            self.answer_permission_in(&chat, tool_id, option_id, cx);
        }
    }

    /// Answers a permission card of any chat (the open one, or a card on the 🤖 board).
    pub(super) fn answer_permission_in(&mut self, chat_id: &str, tool_id: &str, option_id: Option<String>, cx: &mut Context<Self>) {
        let Some(reply) = self.live.get_mut(chat_id).and_then(|l| l.replies.remove(tool_id)) else {
            // Already answered or cancelled (Detener, the agent ended).
            self.assistant.update(cx, |p, cx| {
                p.chat_by_id_mut(chat_id).resolve_permission(tool_id, PermState::Cancelled);
                cx.notify();
            });
            return;
        };
        let (options, targets) = {
            let panel = self.assistant.read(cx);
            let Some(chat) = panel.chat_by_id(chat_id) else { return };
            let options = chat
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Permission(c) if c.tool_id == tool_id => Some(c.options.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let targets: Vec<PathBuf> = chat
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Tool { info, .. } if info.id == tool_id => Some(info.diffs.iter().map(|d| d.path.clone()).collect()),
                    _ => None,
                })
                .unwrap_or_default();
            (options, targets)
        };
        let reject = || match options.iter().find(|o| o.kind == PermKind::RejectOnce) {
            Some(o) => PermissionAnswer::Selected(o.id.clone()),
            None => PermissionAnswer::Cancelled,
        };
        let mut notice = None;
        let (answer, state) = match option_id {
            None => (reject(), PermState::Rejected),
            Some(id) => {
                let dirty: Vec<PathBuf> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| t.dirty && targets.iter().any(|p| same_path(p, &t.path)))
                    .map(|t| t.path.clone())
                    .collect();
                let mut failed = Vec::new();
                for path in &dirty {
                    if !self.save_tabs(Some(path), cx) {
                        failed.push(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                    }
                }
                if !dirty.is_empty() {
                    self.git.update(cx, |g, cx| g.refresh(cx));
                }
                if failed.is_empty() {
                    (PermissionAnswer::Selected(id), PermState::Accepted)
                } else {
                    notice = Some(failed.join(", "));
                    (reject(), PermState::Rejected)
                }
            }
        };
        reply.answer(answer);
        self.assistant.update(cx, |p, cx| {
            p.chat_by_id_mut(chat_id).resolve_permission(tool_id, state);
            if let Some(files) = notice {
                p.chat_by_id_mut(chat_id).items.push(Item::Notice("ai.save_failed", files, None));
            }
            p.after_batch(cx);
        });
        cx.notify();
    }

    /// "Ver en grande": the waiting card's whole diff in the center. Answers go through the same
    /// path as the card; Esc closes it and the card keeps waiting.
    fn open_big_diff(&mut self, tool_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.assistant_active_id.clone() else { return };
        let (diffs, accept) = {
            let chat = self.assistant.read(cx).chat();
            let waiting = chat.items.iter().find_map(|i| match i {
                Item::Permission(c) if c.tool_id == tool_id && c.state == PermState::Waiting => Some(c.options.clone()),
                _ => None,
            });
            let Some(options) = waiting else { return };
            let diffs = chat.items.iter().find_map(|i| match i {
                Item::Tool { info, .. } if info.id == tool_id => Some(info.diffs.clone()),
                _ => None,
            });
            (diffs.unwrap_or_default(), crate::ui::assistant_card::accept_option(&options))
        };
        let tool = tool_id.to_string();
        let view = cx.new(|cx| crate::ui::big_diff::BigDiff::new(chat_id, tool, &diffs, accept, cx));
        self._overlay_subs.insert(
            "big-diff",
            cx.subscribe_in(&view, window, |this, _, ev: &crate::ui::big_diff::BigDiffEvent, window, cx| {
                match ev {
                    crate::ui::big_diff::BigDiffEvent::Answer { chat_id, tool_id, option_id } => {
                        if this.assistant_active_id.as_deref() == Some(chat_id.as_str()) {
                            this.answer_permission(tool_id, option_id.clone(), cx);
                        }
                    }
                    crate::ui::big_diff::BigDiffEvent::Close => {}
                }
                this.big_diff = None;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }),
        );
        view.update(cx, |v, cx| v.focus(window, cx));
        self.big_diff = Some(view);
        cx.notify();
    }

    /// The big diff closes once its card no longer waits (answered on the card, Detener, the agent ended).
    pub(super) fn close_stale_big_diff(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.big_diff.as_ref() else { return };
        let tool = view.read(cx).tool_id().to_string();
        let waiting = self.assistant.read(cx).chat().items.iter().any(|i| matches!(i, Item::Permission(c) if c.tool_id == tool && c.state == PermState::Waiting));
        if !waiting {
            self.big_diff = None;
            cx.notify();
        }
    }

    /// Instalar: `npm install` of the adapter in the output panel; when it ends well, connect.
    fn install_adapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = tools_dir(&local_app_data());
        let line = install_line(&tools);
        if self.program_alive() {
            window.push_notification(t(LANG, "ai.busy"), cx);
            return;
        }
        // raw on Windows: the quoted prefix path must reach cmd.exe as written.
        let mut cmd = zeus_core::shell_command(&line);
        cmd.current_dir(std::env::temp_dir());
        self.spawn_output(cmd, OutputKind::Process, cx);
        // Follow this very process: if ▶ replaces it, its exit code says nothing about the install.
        let Some(installer) = self.output_child.as_ref().map(|c| c.id()) else { return };
        self.assistant.update(cx, |p, cx| p.set_setup(Setup::Installing, cx));
        self.run_state = RunState::Done(t(LANG, "ai.installing"));
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let done = this.update_in(cx, |this, window, cx| {
                let current = this.output_child.as_ref().map(|c| c.id());
                match generator_outcome(current, installer, this.last_exit) {
                    Outcome::Waiting => return false,
                    Outcome::Finished(true) => this.ensure_agent(window, cx),
                    // Failed or stopped while updating: the old adapter is still there and works, so
                    // connect with it (the banner offers the update again).
                    Outcome::Finished(false) | Outcome::Cancelled if adapter_installed(&tools) => this.ensure_agent(window, cx),
                    // Failed or stopped: the install screen again, the npm output stays below.
                    Outcome::Finished(false) | Outcome::Cancelled => {
                        let command = line.clone();
                        this.assistant.update(cx, |p, cx| p.set_setup(Setup::Install { command }, cx));
                    }
                }
                cx.notify();
                true
            });
            if done.unwrap_or(true) {
                break;
            }
        })
        .detach();
    }

    /// Keeps the chip (active file, unsaved, selection) and the "Guardar y aceptar" paths current.
    /// Called from `render`, where the status bar reads the active tab too.
    pub(super) fn sync_assistant(&self, cx: &mut App) {
        if !self.assistant_open {
            return;
        }
        let attachment = self.tabs.active().map(|tab| Attachment {
            path: tab.path.clone(),
            label: tab.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            unsaved: tab.dirty,
            selection: self.editor_selection_lines(cx),
        });
        let dirty_tabs: Vec<PathBuf> = self.tabs.tabs().iter().filter(|t| t.dirty).map(|t| t.path.clone()).collect();
        let mut dirty: HashSet<PathBuf> = dirty_tabs.iter().cloned().collect();
        // The card compares the agent's paths exactly: add them in the agent's spelling.
        for item in &self.assistant.read(cx).chat().items {
            if let Item::Tool { info, .. } = item {
                for d in &info.diffs {
                    if dirty_tabs.iter().any(|p| same_path(p, &d.path)) {
                        dirty.insert(d.path.clone());
                    }
                }
            }
        }
        self.assistant.update(cx, |p, _| {
            p.set_attachment(attachment);
            p.set_dirty_paths(dirty);
        });
    }

    /// Called when a drag of the main dividers ends: remember the Asistente width.
    pub(super) fn assistant_resized(&mut self, sizes: &[Pixels]) {
        if !self.assistant_open || sizes.len() < 3 {
            return;
        }
        let w = f32::from(sizes[2]).clamp(300., 720.);
        if self.settings.assistant_width.is_none_or(|old| (old - w).abs() > 4.) {
            self.settings.assistant_width = Some(w);
            let _ = self.settings.save(&settings_dir());
        }
    }

    /// Chats with a process that are thinking or waiting for an answer (closing would stop them).
    pub(super) fn working_chats(&self, cx: &App) -> usize {
        self.live_infos(cx).iter().filter(|l| matches!(l.dot, ChatDot::Busy | ChatDot::NeedsYou)).count()
    }

    /// The agents' processes for the usage monitor.
    pub(super) fn agent_pids(&self) -> Vec<u32> {
        self.live.values().filter_map(|l| l.handle.as_ref().map(|a| a.pid())).collect()
    }
}
