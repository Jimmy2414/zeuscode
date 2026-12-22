//! The ZeusCode work window: file tree, tabs, editor, ▶, output / serial monitor, status bar.
//! Decisions live in `crate::model`; this file only draws and wires.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::{Diagnostic as EditorDiagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{Editor, EditorState, InputEvent, Position, TabSize, TextDecoration, TextDecorationCollection};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::tree::{tree, TreeItem, TreeState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable as _, IconName, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use zeus_board::{
    choose_port, compile, compile_and_upload, list_ports, monitor_command, ArduinoCli, BoardError, DetectedPort, PortChoice,
    ProjectPrefs,
};
use zeus_core::{no_console_window, t, tf, Diagnostic, Lang, Severity, SystemRunner};
use zeus_lsp::{find_tools, language_for, LanguageId};

use crate::model::bar::{bar_layout, dev_url, package_scripts, BarKind, BarLayout};
use crate::model::diagnostics::{first_error, marks_for, source_path};
use crate::model::files::{project_kind, real_path, scan, FileNode, ProjectKind};
use crate::model::run::{kill_tree_args, compile_only_fqbn, compile_only_text, outcome_text, plan_run, RunGuard, RunPlan, RunState};
use crate::model::serial::{MonitorCoordinator, SerialBuffer, BAUD_RATES, DEFAULT_BAUD};
use crate::model::settings::{settings_dir, Appearance, Settings, UiMode};
use crate::model::tabs::{CloseResult, Tabs};
use crate::model::zoom::{code_zoom, pinch_steps, wheel_line_steps, wheel_pixel_steps, Zoom, ZoomGesture};
use crate::ui::lsp_bridge::{LspBridge, LspCompletion, LspHover, TsLive};
use crate::ui::theme;
use crate::ui::commit_view::{CloseCommit, CommitView};
use crate::ui::diff_view::{CloseDiff, DiffView};
use crate::ui::git_panel::{GitPanel, GitPanelEvent};
use crate::model::commands::{all as all_commands, spec as command_spec, CommandId};
use crate::model::new_project::{generator_outcome, Outcome, commands as new_project_commands, css_tailwind_patch, should_open, vite_tailwind_patch, Kind as NewKind, NewProject};
use crate::ui::new_project::{default_parent, NewProjectEvent, NewProjectForm};
use crate::model::console_log::{old_console_files, hooked as console_hooked, install_hook, node_options, parse_ndjson, tail};
use crate::ui::console_inline::{ConsoleInlays, ConsoleShared};
use crate::ui::map_view::{MapEvent, MapView};
use crate::ui::palette::{CommandPalette, PaletteEvent};
use crate::ui::search_panel::{ProjectSearch, ProjectSearchEvent};
use crate::ui::terminal_view::{TerminalView, ToggleTerminal};
use crate::ui::usage_panel::UsageMonitor;
use crate::ui::assistant::{AssistantEvent, AssistantPanel};

mod assistant_wiring;
mod worktree_wiring;
mod servers_panel;
mod plans_panel;
mod board_panel;
mod brain_panel;
mod debug_panel;
mod supabase_panel;
mod api_panel;
mod linear_panel;
mod shell;
use shell::underline_tab;

const LANG: Lang = Lang::Es;

/// Settings read from another editor, waiting for "Aplicar".
struct PendingImport {
    text: String,
    appearance: Option<Appearance>,
    theme: Option<String>,
    font_size: Option<f32>,
}

/// Other editors installed on this machine (VS Code, Cursor, Antigravity, Zed).
fn import_sources() -> Vec<crate::model::import::ImportSource> {
    let appdata = zeus_core::paths::config_base();
    let home = zeus_core::paths::home();
    crate::model::import::find_sources(&appdata, &home)
}
const MAX_TREE_ENTRIES: usize = 5000;

actions!(zeus, [OpenFolder, SaveFile, Run, CloseTab, ToggleBottomMax, Quit, FindInProject, OpenPalette, ToggleAssistant, ZoomIn, ZoomOut, ZoomReset, ToggleSidebar, ToggleBottomPanel, ToggleBreakpoint, DebugContinue, DebugStepOver, DebugStepInto, DebugStepOut, DebugStop]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFolder, None),
        KeyBinding::new("ctrl-s", SaveFile, None),
        KeyBinding::new("ctrl-r", Run, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("ctrl-shift-f", FindInProject, None),
        KeyBinding::new("ctrl-shift-p", OpenPalette, None),
        KeyBinding::new("ctrl-l", ToggleAssistant, None),
        KeyBinding::new("ctrl-=", ZoomIn, None),
        KeyBinding::new("ctrl-+", ZoomIn, None),
        KeyBinding::new("ctrl-shift-=", ZoomIn, None),
        KeyBinding::new("ctrl--", ZoomOut, None),
        KeyBinding::new("ctrl-0", ZoomReset, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-k", OpenPalette, None),
        // The debugger, with Visual Studio's keys.
        KeyBinding::new("f9", ToggleBreakpoint, None),
        KeyBinding::new("f5", DebugContinue, None),
        KeyBinding::new("f10", DebugStepOver, None),
        KeyBinding::new("f11", DebugStepInto, None),
        KeyBinding::new("shift-f11", DebugStepOut, None),
        KeyBinding::new("shift-f5", DebugStop, None),
        KeyBinding::new("ctrl-j", ToggleBottomPanel, None),
    ]);
    crate::ui::assistant::bind_keys(cx);
}

fn local_app_data() -> PathBuf {
    zeus_core::paths::data_base()
}

fn tool_dirs() -> Vec<PathBuf> {
    vec![
        local_app_data().join("ZeusCode").join("tools"),
        local_app_data().join(r"Programs\arduino-ide\resources\app\lib\backend\resources"),
    ]
}

fn board_data_dir() -> PathBuf {
    local_app_data().join("ZeusCode").join("board-data")
}

fn find_tool(name: &str) -> PathBuf {
    tool_dirs()
        .into_iter()
        .map(|d| d.join(format!("{name}.exe")))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn highlight_name(path: &Path) -> &'static str {
    match language_for(path) {
        Some(LanguageId::Arduino) => "cpp",
        Some(LanguageId::JavaScript) => "javascript",
        Some(LanguageId::TypeScript) => "typescript",
        None => "text",
    }
}

fn to_tree_items(nodes: &[FileNode]) -> Vec<TreeItem> {
    nodes
        .iter()
        .map(|n| {
            let item = TreeItem::new(n.path.to_string_lossy().to_string(), n.name.clone());
            if n.is_dir {
                item.children(to_tree_items(&n.children))
            } else {
                item
            }
        })
        .collect()
}

fn live_severity(s: lsp_types::DiagnosticSeverity) -> DiagnosticSeverity {
    match s {
        lsp_types::DiagnosticSeverity::ERROR => DiagnosticSeverity::Error,
        lsp_types::DiagnosticSeverity::WARNING => DiagnosticSeverity::Warning,
        _ => DiagnosticSeverity::Info,
    }
}

fn editor_severity(s: Severity) -> DiagnosticSeverity {
    match s {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
        Severity::Note => DiagnosticSeverity::Info,
    }
}

type DialogAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// "Unsaved changes" dialog with three explicit buttons. Closing it any other way (X, Esc) keeps everything.
fn ask_unsaved(window: &mut Window, cx: &mut App, message_key: &'static str, save_key: &'static str, on_save: DialogAction, on_discard: DialogAction) {
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let (save, discard) = (on_save.clone(), on_discard.clone());
        dialog.title(t(LANG, "dialog.unsaved_title")).description(t(LANG, message_key)).close_button(true).footer(
            h_flex()
                .gap_2()
                .justify_end()
                .w_full()
                .child(Button::new("unsaved-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| {
                    window.close_dialog(cx);
                }))
                .child(Button::new("unsaved-discard").danger().label(t(LANG, "dialog.discard")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    discard(window, cx);
                }))
                .child(Button::new("unsaved-save").primary().label(t(LANG, save_key)).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    save(window, cx);
                })),
        )
    });
}

/// Text output shown in the bottom panel (serial monitor or a Node process).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    Chats,
    Servers,
    Plans,
    Brain,
    Supabase,
    Api,
    Linear,
    Files,
    Search,
    Git,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Output,
    Terminal,
    /// 🐞 the debugger: buttons, variables and call stack.
    Debug,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutputKind {
    Serial,
    Process,
}

pub struct Workspace {
    focus_handle: FocusHandle,
    root: Option<PathBuf>,
    kind: ProjectKind,
    tree_state: Entity<TreeState>,
    editor: Entity<EditorState>,
    tabs: Tabs,
    /// Unsaved editor text of tabs that are not on screen.
    unsaved: HashMap<PathBuf, String>,
    run_state: RunState,
    guard: RunGuard,
    ports: Vec<DetectedPort>,
    selected_port: Option<String>,
    board_error: Option<String>,
    diagnostics: Vec<Diagnostic>,
    /// Folder the last compilation ran in (diagnostic paths are relative to it).
    diag_root: Option<PathBuf>,
    output: Arc<Mutex<SerialBuffer>>,
    output_kind: OutputKind,
    output_child: Option<Child>,
    /// How the last output process ended (`Some(success)`), `None` while running or if it was stopped.
    last_exit: Option<bool>,
    /// The "Nuevo proyecto" form, shown in the center.
    new_project: Option<Entity<NewProjectForm>>,
    /// Inline console.log values and the file the editor shows.
    console: ConsoleShared,
    /// Stops the reader of the current run's console file.
    console_stop: Option<Arc<AtomicBool>>,
    /// Lines of the open file, to notice edits that move lines (their logs would be misplaced).
    console_lines: usize,
    /// Set while the editor loads a tab, so loading is not taken as an edit.
    loading_tab: bool,
    show_output: bool,
    pending_import: Option<PendingImport>,
    /// The bottom panel fills the whole center (editor hidden).
    bottom_max: bool,
    bottom: BottomTab,
    /// Open terminals (the first starts when the tab is first shown) and the one on screen.
    terminals: Vec<Entity<TerminalView>>,
    active_term: usize,
    coordinator: MonitorCoordinator,
    baud: u32,
    settings: Settings,
    lsp: LspBridge,
    lsp_ticks: u32,
    usage: UsageMonitor,
    left: LeftTab,
    /// package.json scripts of the open folder, and the one ▶ runs.
    scripts: Vec<String>,
    script: Option<String>,
    git: Entity<GitPanel>,
    search: Entity<ProjectSearch>,
    map: Entity<MapView>,
    /// Ver → Mapa: the Map takes the whole window instead of the files and the editor.
    map_open: bool,
    palette: Option<Entity<CommandPalette>>,
    /// A file's changes shown in place of the editor.
    diff: Option<Entity<DiffView>>,
    /// A commit from the history, in the center (under an open diff).
    commit_view: Option<Entity<CommitView>>,
    /// The conflict resolver (a pull or a chat's merge stopped on conflicts), in the center.
    conflict_view: Option<Entity<crate::ui::conflict_view::ConflictView>>,
    /// "Ver en grande" of a permission's diff, in the center.
    big_diff: Option<Entity<crate::ui::big_diff::BigDiff>>,
    /// 🔀 the PR assistant, in the center.
    pr_view: Option<Entity<crate::ui::pr_view::PrView>>,
    /// 🔀 A PR shown next to the code (the divider between them drags).
    pr_side: Option<Entity<crate::ui::pr_side::PrSide>>,
    /// Ver → Componentes (and the installer's checkboxes), in the center.
    components: Option<Entity<crate::ui::components_view::ComponentsView>>,
    /// The Asistente (Claude Code) panel on the right, and whether it is shown.
    assistant: Entity<AssistantPanel>,
    assistant_open: bool,
    /// The chats that have a Claude Code process (or are starting one), by chat id.
    live: HashMap<String, assistant_wiring::LiveChat>,
    /// The chats of the open project (titles and session ids, never their text).
    chats: crate::model::chats::ChatIndex,
    /// Counter for agent starts: each live chat keeps the number it started with, so an old
    /// check or drain loop sees it was replaced and stops.
    agent_gen: u64,
    /// The chat shown in the Asistente panel.
    assistant_active_id: Option<String>,
    /// The chat being renamed in the list, and its text box.
    renaming: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    /// The 30 s loop that closes quiet chats is running.
    idle_loop: bool,
    /// `codex-acp` is installed: ＋ Nuevo offers Claude or Codex.
    codex_found: bool,
    /// Leftover of trackpad pinches and precision-wheel zooms (less than a whole step).
    zoom_gesture: ZoomGesture,
    /// The output panel's scroll: it follows the newest line while the user is at the bottom.
    /// The Salida panel: a read-only editor, so its text can be selected and copied.
    output_view: Entity<EditorState>,
    /// What `output_view` shows now (it is refreshed only when the output changed).
    output_shown: String,
    /// With Ctrl held, the link under the mouse in the Salida (byte range), drawn underlined.
    output_link: TextDecorationCollection,
    output_link_at: Option<std::ops::Range<usize>>,
    /// 🔌 local servers listening on a port, read every few seconds.
    servers: Vec<crate::model::servers::Server>,
    /// Processes started by ZeusCode (from the usage sampler): their servers are marked as ours.
    our_pids: Vec<u32>,
    /// Ctrl+B: the left panel is shown (folded away for more code on small screens).
    left_open: bool,
    /// Foco: the side panel was opened by the mouse at the left edge; it closes when the mouse leaves.
    left_peek: bool,
    /// Foco: the shortcuts hint at the bottom shows until this moment.
    focus_hint_until: Option<std::time::Instant>,
    /// When Claude's usage limit resets (from the last limit error), until a turn ends well again.
    limit_reset: Option<String>,
    /// The CI state of the checked-out branch (`gh run list`), when gh and a run exist.
    ci: Option<crate::model::pr::Ci>,
    /// 🗄️ Supabase schema and migrations of the project, and the new migration's name box.
    supa: supabase_panel::SupaView,
    supa_name: Entity<gpui_kit::component::input::InputState>,
    /// 🌐 the project's .http requests.
    api: api_panel::ApiView,
    /// 🎫 Linear issues, and the box to paste the token once.
    linear: linear_panel::LinearView,
    linear_token: Entity<gpui_kit::component::input::InputState>,
    linear_branch: Entity<gpui_kit::component::input::InputState>,
    /// 2-D: the chat explaining a bug, and the file and line its note goes next to.
    bug_watch: Option<(String, PathBuf, u32)>,
    /// 🐞 breakpoints and the debug session.
    debugger: debug_panel::Debugger,
    /// 🧠 the open project's note in the vault.
    brain: brain_panel::BrainView,
    /// 🤖 the agents board is in the center.
    board_open: bool,
    /// 📋 the project's plans, and which ones are unfolded.
    plans: Vec<crate::model::plans::Plan>,
    open_plans: HashSet<PathBuf>,
    /// A newer release on GitHub, and whether its Setup is being downloaded.
    update: Option<crate::model::update::Release>,
    updating: bool,
    /// The Claude Code copies (worktrees) the chats work in, by chat id, as last read from git.
    chat_copies: HashMap<String, worktree_wiring::ChatCopy>,
    /// The last copy path seen in each chat's tools (so the same old hint is not followed again).
    copy_hints: HashMap<String, String>,
    _subscriptions: Vec<Subscription>,
    /// One subscription per overlay (palette, form, diff, commit): opening it again replaces the old one.
    _overlay_subs: HashMap<&'static str, Subscription>,
}

impl Workspace {
    pub fn new(folder: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("text".to_string())
                .line_number(true)
                .indent_guides(true)
                .tab_size(TabSize { tab_size: 2, hard_tabs: false })
                .soft_wrap(false)
                .placeholder(t(LANG, "app.no_sketch"))
        });
        let output_view = cx.new(|cx| {
            let mut s = EditorState::new(window, cx).language("text".to_string()).line_number(false).soft_wrap(true);
            s.set_readonly(true, cx);
            s
        });
        let lsp = LspBridge::new(find_tools(&tool_dirs(), &board_data_dir()));
        let console = ConsoleShared::default();
        editor.update(cx, |state, _| {
            state.lsp_mut().completion_provider = Some(Rc::new(LspCompletion(lsp.clone())));
            state.lsp_mut().hover_provider = Some(Rc::new(LspHover(lsp.clone())));
            state.lsp_mut().inlay_hint_provider = Some(Rc::new(ConsoleInlays(console.clone())));
        });
        let subscriptions = vec![cx.subscribe(&editor, |this: &mut Self, editor, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = editor.read(cx).text().to_string();
                this.console_edited(&editor, &text, cx);
                this.tabs.mark_edited(&text);
                this.lsp.edited();
                cx.notify();
            } else if matches!(ev, InputEvent::Blur) && this.assistant_open {
                // The chip shows the selection: refresh it when the user leaves the editor.
                cx.notify();
            }
        })];
        let tree_state = cx.new(|cx| TreeState::new(cx));

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(this) = weak.upgrade() else { return true };
            Workspace::request_close(this, window, cx)
        });

        let settings = Settings::load(&settings_dir());
        let settings_mode = settings.ui_mode;
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            root: None,
            kind: ProjectKind::Other,
            tree_state,
            editor,
            tabs: Tabs::default(),
            unsaved: HashMap::new(),
            run_state: RunState::Idle,
            guard: RunGuard::default(),
            ports: Vec::new(),
            selected_port: None,
            board_error: None,
            diagnostics: Vec::new(),
            diag_root: None,
            output: Arc::new(Mutex::new(SerialBuffer::default())),
            output_kind: OutputKind::Serial,
            output_child: None,
            last_exit: None,
            new_project: None,
            console,
            console_stop: None,
            console_lines: 0,
            loading_tab: false,
            show_output: false,
            bottom_max: false,
            pending_import: None,
            bottom: BottomTab::Output,
            terminals: vec![cx.new(|cx| TerminalView::new(folder.clone().unwrap_or_else(std::env::temp_dir), cx))],
            active_term: 0,
            coordinator: MonitorCoordinator::default(),
            baud: DEFAULT_BAUD,
            settings,
            lsp,
            lsp_ticks: 0,
            usage: UsageMonitor::default(),
            left: LeftTab::Files,
            scripts: Vec::new(),
            script: None,
            git: cx.new(|cx| GitPanel::new(window, cx)),
            search: cx.new(|cx| ProjectSearch::new(window, cx)),
            map: cx.new(|cx| MapView::new(find_tools(&tool_dirs(), &board_data_dir()).ts_server, cx)),
            map_open: false,
            palette: None,
            diff: None,
            commit_view: None,
            conflict_view: None,
            big_diff: None,
            components: None,
            pr_view: None,
            pr_side: None,
            assistant: cx.new(|cx| AssistantPanel::new(window, cx)),
            assistant_open: false,
            live: HashMap::new(),
            chats: Default::default(),
            agent_gen: 0,
            assistant_active_id: None,
            renaming: None,
            idle_loop: false,
            codex_found: false,
            zoom_gesture: ZoomGesture::default(),
            output_link: output_view.update(cx, |s, cx| s.create_decorations_collection(Vec::new(), cx)),
            output_view,
            output_shown: String::new(),
            output_link_at: None,
            servers: Vec::new(),
            our_pids: Vec::new(),
            update: None,
            updating: false,
            left_open: settings_focus_left(&settings_mode),
            left_peek: false,
            focus_hint_until: None,
            plans: Vec::new(),
            open_plans: HashSet::new(),
            board_open: false,
            limit_reset: None,
            brain: Default::default(),
            ci: None,
            debugger: Default::default(),
            bug_watch: None,
            supa: Default::default(),
            api: Default::default(),
            linear: Default::default(),
            linear_token: cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(true).placeholder("lin_api_…")),
            linear_branch: cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx)),
            supa_name: cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder(t(LANG, "supa.name_placeholder"))),
            chat_copies: HashMap::new(),
            copy_hints: HashMap::new(),
            _subscriptions: subscriptions,
            _overlay_subs: HashMap::new(),
        };
        let map = this.map.clone();
        this._subscriptions.push(cx.subscribe_in(&map, window, |this, map, ev: &MapEvent, window, cx| match ev {
            MapEvent::Drop { src, dest_parent } => {
                // The move works on the files on disk: unsaved edits would be left behind, and
                // saving them for the user would keep edits a cancelled move never needed.
                this.stash_active(cx);
                if this.tabs.any_dirty() {
                    window.push_notification(t(LANG, "map.unsaved"), cx);
                    return;
                }
                let (src, dest_parent) = (src.clone(), dest_parent.clone());
                map.update(cx, |m, cx| m.plan(src, dest_parent, window, cx));
            }
            MapEvent::Moved { from, to } => this.after_move(from.clone(), to.clone(), window, cx),
            MapEvent::Close => {
                // What was being looked at in the Map stays open in the editor.
                let seen = this.map.read(cx).previewed();
                this.toggle_map(window, cx);
                if let Some(path) = seen {
                    this.open_file(path, window, cx);
                }
            }
            MapEvent::Notify(msg) => window.push_notification(msg.clone(), cx),
        }));
        let search = this.search.clone();
        this._subscriptions.push(cx.subscribe_in(&search, window, |this, _, ev: &ProjectSearchEvent, window, cx| match ev {
            ProjectSearchEvent::Open { path, line } => this.open_file_at(path.clone(), *line, window, cx),
        }));
        let git = this.git.clone();
        this._subscriptions.push(cx.subscribe_in(&git, window, |this, _, ev: &GitPanelEvent, window, cx| match ev {
            GitPanelEvent::OpenDiff { path, staged } => this.open_diff(path.clone(), *staged, window, cx),
            GitPanelEvent::RunInTerminal(line) => this.run_in_terminal(line.clone(), window, cx),
            GitPanelEvent::OpenCommit { hash } => this.open_commit(hash.clone(), window, cx),
            GitPanelEvent::OpenPr(branch) => this.open_pr_assistant(branch.clone(), window, cx),
            GitPanelEvent::ShowPr(target) => this.show_pr(target.clone(), window, cx),
            GitPanelEvent::OpenFolder(folder) => this.open_folder(folder.clone(), window, cx),
            GitPanelEvent::AskAi(text) => {
                this.new_chat(window, cx);
                this.assistant.update(cx, |p, cx| p.set_input_text(text, window, cx));
            }
            GitPanelEvent::PrCreated(url) => {
                window.push_notification(tf(LANG, "git.pr_created", &[("url", url)]), cx);
                cx.open_url(url);
            }
            GitPanelEvent::BranchChanged => {
                this.reload_from_disk(window, cx);
                this.refresh_copies(window, cx);
            }
            GitPanelEvent::ResolveConflict { path, kind } => {
                // The conflict list stays at hand next to the resolver (Foco keeps the panel closed).
                if this.settings.ui_mode != UiMode::Focus {
                    this.left = LeftTab::Git;
                    this.left_open = true;
                }
                this.open_conflict(path.clone(), *kind, window, cx)
            }
            GitPanelEvent::OpenIncomingDiff(path) => this.open_incoming_diff(path.clone(), window, cx),
            GitPanelEvent::MergeEnded => {
                this.conflict_view = None;
                this.reload_from_disk(window, cx);
                cx.notify();
            }
        }));
        this._subscriptions.push(cx.observe(&git, |_, _, cx| cx.notify()));
        let assistant = this.assistant.clone();
        this._subscriptions.push(cx.subscribe_in(&assistant, window, |this, _, ev: &AssistantEvent, window, cx| {
            this.on_assistant_event(ev, window, cx)
        }));
        if let Some(folder) = folder {
            this.open_folder(folder, window, cx);
        }
        this.refresh_ports(cx);
        this.start_servers_loop(window, cx);
        // CI of the branch, every minute (silent without gh or without runs).
        cx.spawn(async move |this, cx| loop {
            let Ok(target) = this.update(cx, |this, cx| this.root.clone().zip(this.git.read(cx).branch())) else { break };
            let ci = match target {
                Some((root, branch)) => cx
                    .background_executor()
                    .spawn(async move {
                        let mut cmd = Command::new("gh");
                        cmd.args(["run", "list", "--branch", &branch, "--limit", "1", "--json", "status,conclusion"]).current_dir(&root);
                        no_console_window(&mut cmd);
                        cmd.output().ok().and_then(|o| crate::model::pr::parse_ci(&String::from_utf8_lossy(&o.stdout)))
                    })
                    .await,
                None => None,
            };
            if this.update(cx, |this, cx| {
                if this.ci != ci {
                    this.ci = ci;
                    cx.notify();
                }
            }).is_err() {
                break;
            }
            cx.background_executor().timer(Duration::from_secs(60)).await;
        })
        .detach();
        // Is there a newer ZeusCode? (GitHub releases; silent when offline or the repo is private.)
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { crate::model::update::check(env!("CARGO_PKG_VERSION")) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The window opens by itself once per version: after "Más tarde" only the ⬆ button opens it.
                if let Some(rel) = found.clone() {
                    let v = version_text(rel.version);
                    if this.settings.update_later.as_deref() != Some(v.as_str()) {
                        this.show_update(rel, window, cx);
                    }
                }
                this.update = found;
                cx.notify();
            });
        })
        .detach();
        this.lsp.set_ts_off(this.settings.ts_live_off);
        // ⚡ usage: sample every 2 s on a background thread, then update the bar and the alarm.
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let Ok(sample) = this.update(cx, |this, _| this.usage.sampler()) else { break };
            let samples = cx.background_executor().spawn(async move { sample() }).await;
            if this.update_in(cx, |this, window, cx| this.apply_usage(samples.0, samples.1, window, cx)).is_err() {
                break;
            }
        })
        .detach();
        // Live errors: send batched changes and pick up diagnostics every 300 ms.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if this.update(cx, |this, cx| this.lsp_tick(cx)).is_err() {
                break;
            }
        })
        .detach();
        // Keyboard shortcuts only reach a view that holds the focus.
        if this.tabs.is_empty() {
            this.focus_handle.focus(window, cx);
        }
        this
    }

    /// `true` when the window may close now; with unsaved files it asks first (and closes from the dialog).
    fn request_close(this: Entity<Workspace>, window: &mut Window, cx: &mut App) -> bool {
        if !this.read(cx).tabs.any_dirty() {
            if this.read(cx).working_chats(cx) > 0 {
                Workspace::ask_close_working(this, window, cx);
                return false;
            }
            this.update(cx, |this, _| this.shutdown());
            return true;
        }
        let save = this.clone();
        let discard = this;
        ask_unsaved(
            window,
            cx,
            "dialog.unsaved_window",
            "dialog.save_all",
            Rc::new(move |window, cx| {
                // A failed save keeps the window open: never lose a student's work.
                if save.update(cx, |this, cx| this.save_all(cx)) {
                    Workspace::close_now_or_ask(save.clone(), window, cx);
                }
            }),
            Rc::new(move |window, cx| Workspace::close_now_or_ask(discard.clone(), window, cx)),
        );
        false
    }

    /// After the unsaved-files dialog: close, unless chats are still working (then ask about them).
    fn close_now_or_ask(this: Entity<Workspace>, window: &mut Window, cx: &mut App) {
        if this.read(cx).working_chats(cx) > 0 {
            // A dialog cannot open from inside the one that is closing: next frame.
            window.defer(cx, move |window, cx| Workspace::ask_close_working(this, window, cx));
            return;
        }
        this.update(cx, |this, _| this.shutdown());
        window.remove_window();
    }

    /// Chats are thinking or waiting for an answer: closing stops them, so ask first.
    fn ask_close_working(this: Entity<Workspace>, window: &mut Window, cx: &mut App) {
        let n = this.read(cx).working_chats(cx);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .title(t(LANG, "chats.quit_title"))
                .description(tf(LANG, "chats.quit_working", &[("n", &n.to_string())]))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("quit-cancel").ghost().label(t(LANG, "dialog.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("quit-anyway").danger().label(t(LANG, "chats.quit_anyway")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            this.update(cx, |this, _| this.shutdown());
                            window.remove_window();
                        })),
                )
        });
    }

    /// Archivo → Salir (Ctrl+Q): same path as closing the window.
    fn on_quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        if Workspace::request_close(cx.entity(), window, cx) {
            window.remove_window();
        }
    }

    // ---------- folder, files, tabs ----------

    fn open_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let folder = real_path(&folder);
        crate::model::settings::push_recent(&mut self.settings.recent_folders, &folder.to_string_lossy());
        let _ = self.settings.save(&settings_dir());
        self.kind = project_kind(&folder);
        let items = to_tree_items(&scan(&folder, MAX_TREE_ENTRIES));
        self.tree_state.update(cx, |state, cx| state.set_items(items, cx));
        let first = zeus_board::check_sketch_layout(&folder).ok();
        for term in &self.terminals {
            term.update(cx, |t, _| t.set_cwd(folder.clone()));
        }
        self.git.update(cx, |g, cx| g.set_root(folder.clone(), cx));
        self.search.update(cx, |s, cx| s.set_root(Some(folder.clone()), cx));
        self.map.update(cx, |m, cx| m.set_root(Some(folder.clone()), cx));
        self.diff = None;
        self.commit_view = None;
        self.new_project = None;
        self.scripts = std::fs::read_to_string(folder.join("package.json")).map(|p| package_scripts(&p)).unwrap_or_default();
        self.script = self.scripts.first().cloned();
        self.root = Some(folder);
        self.assistant_folder_changed(window, cx);
        self.open_plans.clear();
        self.refresh_plans(cx);
        self.refresh_brain(cx);
        self.refresh_supabase(cx);
        if let Some(file) = first {
            self.open_file(file, window, cx);
        }
        cx.notify();
    }

    fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        self.diff = None;
        self.commit_view = None;
        self.conflict_view = None;
        self.new_project = None;
        self.stash_active(cx);
        self.tabs.open(path, text);
        self.show_active_tab(window, cx);
    }

    /// Opens a file and puts the cursor at the start of `line` (1-based), e.g. from a search hit.
    fn open_file_at(&mut self, path: PathBuf, line: u32, window: &mut Window, cx: &mut Context<Self>) {
        let already = self.tabs.active().is_some_and(|t| t.path == path);
        if !already {
            self.open_file(path, window, cx);
        }
        let pos = gpui_kit::component::input::Position { line: line.saturating_sub(1), character: 0 };
        self.editor.update(cx, |e, cx| e.set_cursor_position(pos, window, cx));
    }

    /// Whether a command makes sense right now (the palette lists only those).
    fn command_available(&self, id: CommandId, cx: &App) -> bool {
        match id {
            CommandId::Save | CommandId::CloseTab => self.tabs.active().is_some(),
            CommandId::Run | CommandId::FindInProject | CommandId::ConnectGitHub => self.root.is_some(),
            // Wired by their own tasks (new project form, map view).
            CommandId::ToggleMap => self.root.is_some(),
            CommandId::Components => true,
            CommandId::RunChangedTests => self.root.as_ref().is_some_and(|r| r.join("package.json").is_file()),
            CommandId::ExplainError => self.tabs.active().is_some(),
            CommandId::ArchitectureNew | CommandId::ArchitectureReview => self.root.is_some(),
            CommandId::CreateTest => self.tabs.active().is_some(),
            CommandId::UndoMove => self.map.read(cx).can_undo(),
            _ => true,
        }
    }

    fn on_open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        let available: Vec<CommandId> = all_commands().iter().map(|c| c.id).filter(|id| self.command_available(*id, cx)).collect();
        use crate::ui::palette::PaletteItem;
        // Recent projects (not the open one) and this project's chats, after the commands.
        let mut extra: Vec<(PaletteItem, String)> = Vec::new();
        for f in &self.settings.recent_folders {
            let p = PathBuf::from(f);
            if self.root.as_ref() != Some(&p) {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
                extra.push((PaletteItem::Project(p), format!("📁 {name}")));
            }
        }
        for c in &self.chats.chats {
            let title = if c.title.is_empty() { t(LANG, "chats.untitled") } else { c.title.clone() };
            extra.push((PaletteItem::Chat(c.id.clone()), format!("💬 {title}")));
        }
        // Every side section (in Calma/Foco most of them live only here) and the agents board.
        for (id, tab) in shell::PANELS {
            if tab != LeftTab::Supabase || self.has_supabase() {
                extra.push((PaletteItem::Panel(id), tf(LANG, "palette.panel", &[("name", &shell::left_label(tab))])));
            }
        }
        extra.push((PaletteItem::Panel("board"), tf(LANG, "palette.panel", &[("name", &t(LANG, "board.title"))])));
        // The project's files, last (they are many).
        if let Some(root) = &self.root {
            for (path, rel) in crate::model::files::flat_files(&scan(root, MAX_TREE_ENTRIES), root) {
                extra.push((PaletteItem::File(path), rel));
            }
        }
        let palette = cx.new(|cx| CommandPalette::new(available, extra, window, cx));
        self._overlay_subs.insert("palette", cx.subscribe_in(&palette, window, |this, _, ev: &PaletteEvent, window, cx| {
            this.palette = None;
            match ev {
                PaletteEvent::Pick(PaletteItem::Command(id)) => this.run_command(*id, window, cx),
                PaletteEvent::Pick(PaletteItem::Project(p)) => this.switch_project(p.clone(), window, cx),
                PaletteEvent::Pick(PaletteItem::Chat(id)) => this.open_chat(id, window, cx),
                PaletteEvent::Pick(PaletteItem::File(p)) => this.open_file(p.clone(), window, cx),
                PaletteEvent::Pick(PaletteItem::Panel("board")) => this.toggle_board(cx),
                PaletteEvent::Pick(PaletteItem::Panel(id)) => {
                    if let Some((_, tab)) = shell::PANELS.iter().find(|(p, _)| p == id) {
                        this.open_left(*tab, window, cx);
                    }
                }
                PaletteEvent::Close => this.focus_handle.focus(window, cx),
            }
            cx.notify();
        }));
        self.palette = Some(palette);
        cx.notify();
    }

    /// The one place every command runs from: palette, menu bar and shortcuts.
    fn run_command(&mut self, id: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            CommandId::OpenFolder => self.on_open_folder(&OpenFolder, window, cx),
            CommandId::Save => self.on_save(&SaveFile, window, cx),
            CommandId::CloseTab => self.on_close_tab(&CloseTab, window, cx),
            CommandId::Quit => self.on_quit(&Quit, window, cx),
            CommandId::Run => self.on_run(&Run, window, cx),
            CommandId::ToggleTerminal => self.on_toggle_terminal(&ToggleTerminal, window, cx),
            CommandId::MaximizeBottom => self.on_toggle_bottom_max(&ToggleBottomMax, window, cx),
            CommandId::FindInProject => self.on_find_in_project(&FindInProject, window, cx),
            CommandId::ConnectGitHub => {
                self.left = LeftTab::Git;
                self.git.update(cx, |g, cx| g.open_connect(window, cx));
                cx.notify();
            }
            CommandId::ImportSettings => match import_sources().into_iter().next() {
                Some(src) => self.prepare_import(src, cx),
                None => window.push_notification(t(LANG, "import.none"), cx),
            },
            CommandId::ThemeLight => self.set_appearance(Appearance::Light, window, cx),
            CommandId::ThemeDark => self.set_appearance(Appearance::Dark, window, cx),
            CommandId::NewProject => self.open_new_project(window, cx),
            CommandId::ToggleMap => self.toggle_map(window, cx),
            CommandId::Components => self.open_components(Vec::new(), window, cx),
            CommandId::RunChangedTests => self.run_changed_tests(window, cx),
            CommandId::ExplainError => self.explain_error(window, cx),
            CommandId::ArchitectureNew => {
                self.ask_chat(crate::model::ai_tasks::architecture_new(), window, cx);
            }
            CommandId::ArchitectureReview => self.review_architecture(window, cx),
            CommandId::CreateTest => self.create_test_for_cursor(window, cx),
            CommandId::UndoMove => self.map.update(cx, |m, cx| m.undo_last(cx)),
            CommandId::ToggleAssistant => self.toggle_assistant(window, cx),
            CommandId::UiFull => self.set_ui_mode(UiMode::Full, window, cx),
            CommandId::UiCalm => self.set_ui_mode(UiMode::Calm, window, cx),
            CommandId::UiFocus => self.set_ui_mode(UiMode::Focus, window, cx),
            CommandId::GitPull => {
                self.open_left(LeftTab::Git, window, cx);
                self.git.update(cx, |g, cx| g.bring(window, cx));
            }
            CommandId::ToggleSidebar => self.on_toggle_sidebar(&ToggleSidebar, window, cx),
            CommandId::ToggleBottomPanel => self.on_toggle_bottom_panel(&ToggleBottomPanel, window, cx),
            CommandId::ReportBug => {
                let url = crate::model::report::bug_report_url(env!("CARGO_PKG_VERSION"), &crate::model::report::os_name(), &zeus_core::log::tail(60));
                cx.open_url(&url);
            }
            CommandId::About => self.show_about(window, cx),
        }
    }

    /// A program started with ▶ is still running.
    fn program_alive(&mut self) -> bool {
        self.output_kind == OutputKind::Process && self.output_child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    fn open_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self.program_alive();
        let form = cx.new(|cx| NewProjectForm::new(default_parent(self.root.as_deref()), busy, window, cx));
        self._overlay_subs.insert("form", cx.subscribe_in(&form, window, |this, _, ev: &NewProjectEvent, window, cx| match ev {
            NewProjectEvent::Close => {
                this.new_project = None;
                cx.notify();
            }
            NewProjectEvent::Create(p) => this.create_project(p.clone(), window, cx),
        }));
        self.diff = None;
        self.commit_view = None;
        self.new_project = Some(form);
        cx.notify();
    }

    /// Runs the generator in the output panel; opens the new folder only if it ended well.
    fn create_project(&mut self, p: NewProject, window: &mut Window, cx: &mut Context<Self>) {
        if self.program_alive() {
            window.push_notification(t(LANG, "newp.busy"), cx);
            return;
        }
        // raw on Windows: cmd.exe does not understand Rust's \" escaping of the "@/*" alias.
        let mut cmd = zeus_core::shell_command(&new_project_commands(&p).join(" && "));
        cmd.current_dir(&p.parent);
        self.spawn_output(cmd, OutputKind::Process, cx);
        // Follow this very process: if ▶ replaces it, its exit code says nothing about the project.
        let Some(generator) = self.output_child.as_ref().map(|c| c.id()) else { return };
        self.run_state = RunState::Done(t(LANG, "newp.running"));
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let done = this.update_in(cx, |this, window, cx| {
                let current = this.output_child.as_ref().map(|c| c.id());
                let ok = match generator_outcome(current, generator, this.last_exit) {
                    Outcome::Waiting => return false,
                    Outcome::Cancelled => return true,
                    Outcome::Finished(ok) => ok,
                };
                let dir = p.dir();
                if should_open(ok, dir.is_dir()) {
                    if p.kind == NewKind::Vite && p.tailwind {
                        patch_vite_tailwind(&dir);
                    }
                    this.new_project = None;
                    this.open_folder(dir, window, cx);
                    window.push_notification(t(LANG, "newp.done"), cx);
                    // A template: Claude builds its base on top (the chat's mode applies).
                    if let Some(ask) = crate::model::new_project::template_prompt(p.template, &p.name) {
                        cx.defer_in(window, move |this, window, cx| {
                            this.ask_chat(ask, window, cx);
                        });
                    }
                } else {
                    window.push_notification(t(LANG, "newp.failed"), cx);
                }
                true
            });
            if done.unwrap_or(true) {
                break;
            }
        })
        .detach();
    }

    /// Ver → Mapa: the Map takes the whole window; "Ver archivos" brings back the files and editor.
    fn toggle_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.map_open = !self.map_open && self.root.is_some();
        if self.map_open {
            self.stash_active(cx);
            self.map.update(cx, |m, cx| m.reload(cx));
            self.map.update(cx, |m, cx| m.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// After a folder moved (or moved back): tabs follow it, edited files reload, tree and Git refresh.
    fn after_move(&mut self, from: PathBuf, to: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.rebase(&from, &to);
        let moved: Vec<(PathBuf, String)> = self.unsaved.drain().collect();
        for (p, text) in moved {
            let p = match p.strip_prefix(&from) {
                Ok(rest) => to.join(rest),
                Err(_) => p,
            };
            self.unsaved.insert(p, text);
        }
        if self.tabs.active().is_some_and(|t| t.path.starts_with(&to)) {
            self.show_active_tab(window, cx);
        }
        self.git.update(cx, |g, cx| g.refresh(cx));
        self.reload_from_disk(window, cx);
    }

    /// The files changed on disk (a move, another branch): re-read the open tabs that have no
    /// unsaved edits, and the tree. File work runs off the UI thread.
    fn reload_from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let paths: Vec<PathBuf> = self.tabs.tabs().iter().map(|t| t.path.clone()).collect();
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (texts, items) = cx
                .background_executor()
                .spawn(async move {
                    let texts: HashMap<PathBuf, String> = paths.into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect();
                    (texts, root.map(|r| scan(&r, MAX_TREE_ENTRIES)))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.tabs.refresh_saved(|p| texts.get(p).cloned()) {
                    this.show_active_tab(window, cx);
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

    /// "ZeusCode X está disponible": what's new (the release notes) and Actualizar ahora / Más tarde.
    fn show_update(&mut self, rel: crate::model::update::Release, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity();
        let v = version_text(rel.version);
        let notes = if rel.notes.is_empty() { t(LANG, "update.no_notes") } else { rel.notes.clone() };
        window.open_dialog(cx, move |dialog, _, cx| {
            let (later_ws, now_ws, now_rel, later_v) = (ws.clone(), ws.clone(), rel.clone(), v.clone());
            dialog
                .title(tf(LANG, "update.title", &[("v", &v)]))
                .w(px(560.))
                .close_button(true)
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_sm().text_color(cx.theme().muted_foreground).child(tf(LANG, "update.current", &[("v", env!("CARGO_PKG_VERSION"))])))
                        .child(
                            div()
                                .id("update-notes")
                                .max_h(px(360.))
                                .overflow_y_scroll()
                                .child(gpui_kit::component::text::TextView::markdown("update-notes-md", notes.clone()).selectable(true)),
                        ),
                )
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("update-later").ghost().label(t(LANG, "update.later")).on_click(move |_, window, cx| {
                            later_ws.update(cx, |this, _| {
                                this.settings.update_later = Some(later_v.clone());
                                let _ = this.settings.save(&settings_dir());
                            });
                            window.close_dialog(cx);
                        }))
                        .child(Button::new("update-now").primary().label(t(LANG, "update.now")).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            now_ws.update(cx, |this, cx| this.install_update(now_rel.clone(), window, cx));
                        })),
                )
        });
    }

    /// Downloads the new Setup to a temp folder and runs it; ZeusCode then closes (asking first
    /// about unsaved files) so the installer can replace it.
    fn install_update(&mut self, rel: crate::model::update::Release, window: &mut Window, cx: &mut Context<Self>) {
        if self.updating {
            return;
        }
        self.updating = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let path = std::env::temp_dir().join(rel.url.rsplit('/').next().unwrap_or("ZeusCode-Setup.exe"));
            let p = path.clone();
            let ok = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = Command::new("curl.exe");
                    cmd.args(["-L", "--fail", "-sS", "-o"]).arg(&p).arg(&rel.url);
                    no_console_window(&mut cmd);
                    cmd.status().map(|s| s.success()).unwrap_or(false)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.updating = false;
                if ok && Command::new(&path).spawn().is_ok() {
                    if Workspace::request_close(cx.entity(), window, cx) {
                        window.remove_window();
                    }
                } else {
                    window.push_notification(t(LANG, "update.failed"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 🗄️ `supabase migration up --local`: applies pending migrations to the local database only.
    fn sql_apply_local(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "npx", "supabase", "migration", "up", "--local"]).current_dir(&root);
        self.output.lock().unwrap().clear();
        self.output.lock().unwrap().push_bytes(b"$ npx supabase migration up --local\n");
        self.spawn_output(cmd, OutputKind::Process, cx);
        self.show_output = true;
        self.set_bottom(BottomTab::Output, cx);
    }

    /// 🗄️ Copies the open SQL with a production warning; ZeusCode never runs it against prod.
    fn sql_copy_prod(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active().map(|t| t.path.clone()) else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sql = self.editor.read(cx).text().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(crate::model::sql_safe::prod_copy(&name, &sql)));
        window.push_notification(t(LANG, "sql.copied"), cx);
    }

    /// 2-D · 🐞 Explicar: the error on the cursor's line (else the file's first error, else the line
    /// itself) goes to the chat with its code around; Claude explains why and offers options.
    pub(super) fn explain_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active().map(|t| t.path.clone()) else { return };
        let text = self.editor.read(cx).text().to_string();
        let cursor = self.editor.read(cx).cursor_position().line + 1;
        // Errors of this file: the language server's, then the compiler's (Arduino).
        let mut errors: Vec<(u32, String)> = self
            .lsp
            .diagnostics_for(&path, &self.editor.read(cx).text().clone())
            .into_iter()
            .filter(|m| m.severity == lsp_types::DiagnosticSeverity::ERROR)
            .map(|m| (m.line0 + 1, m.message))
            .collect();
        errors.extend(self.diagnostics.iter().filter(|d| d.path.file_name() == path.file_name()).map(|d| (d.line, d.message.clone())));
        let picked = errors.iter().find(|(l, _)| *l == cursor).or(errors.first()).cloned();
        let (line, message) = match picked {
            Some((l, m)) => (l, Some(m)),
            None => (cursor, None),
        };
        let rel = self.root.as_ref().and_then(|r| path.strip_prefix(r).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|| path.to_string_lossy().into_owned());
        let snip = crate::model::bugflow::snippet(&text, line, 6);
        let ask = crate::model::bugflow::bug_prompt(&rel, line, message.as_deref(), &snip);
        let pos = Position::new(line.saturating_sub(1), 0);
        self.editor.update(cx, |e, cx| e.set_cursor_position(pos, window, cx));
        if let Some(chat) = self.ask_chat(ask, window, cx) {
            self.bug_watch = Some((chat, path, line));
        }
    }

    /// Opens the chat and sends `ask` (or leaves it in the box while Claude is still connecting).
    /// Returns the chat it went to.
    pub(super) fn ask_chat(&mut self, ask: String, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        self.assistant_open = true;
        self.ensure_active_chat(window, cx);
        self.ensure_agent(window, cx);
        let chat = self.assistant_active_id.clone()?;
        let ready = self.assistant.read(cx).chat().phase == crate::model::chat::Phase::Ready;
        if ready {
            self.on_assistant_event(&crate::ui::assistant::AssistantEvent::Send { text: ask, attach: false, images: Vec::new() }, window, cx);
        } else {
            self.assistant.update(cx, |p, cx| p.set_input_text(&ask, window, cx));
        }
        cx.notify();
        Some(chat)
    }

    /// 🔍 Review the project's architecture (its top-level files go with the request).
    fn review_architecture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let files: Vec<String> = scan(&root, 400)
            .iter()
            .flat_map(|n| {
                let top = n.name.clone();
                if n.is_dir { n.children.iter().take(8).map(|c| format!("{top}/{}", c.name)).collect::<Vec<_>>() } else { vec![top] }
            })
            .collect();
        self.ask_chat(crate::model::ai_tasks::architecture_review(&name, &files), window, cx);
    }

    /// 🧪 A test for the function on the cursor's line, with the project's runner.
    fn create_test_for_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active().map(|t| t.path.clone()) else { return };
        let line = self.editor.read(cx).cursor_position().line + 1;
        let text = self.editor.read(cx).text().to_string();
        let code = text.lines().nth(line.saturating_sub(1) as usize).unwrap_or_default().to_string();
        let runner = self.root.as_ref().and_then(|r| std::fs::read_to_string(r.join("package.json")).ok()).and_then(|p| crate::model::ai_tasks::test_runner(&p));
        let rel = self.root.as_ref().and_then(|r| path.strip_prefix(r).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|| path.to_string_lossy().into_owned());
        self.ask_chat(crate::model::ai_tasks::create_test(&rel, line, &code, runner), window, cx);
    }

    /// 2-D: when the bug chat answered, its "why" goes next to the line.
    pub(super) fn bug_answered(&mut self, chat: &str, cx: &mut Context<Self>) {
        let Some((watch, path, line)) = self.bug_watch.clone() else { return };
        if watch != chat {
            return;
        }
        let answer = self.assistant.read(cx).chat_by_id(chat).and_then(|c| {
            c.items.iter().rev().find_map(|i| match i {
                crate::model::chat::Item::Assistant(t) => Some(t.clone()),
                _ => None,
            })
        });
        if let Some(why) = answer.as_deref().and_then(crate::model::bugflow::why_summary) {
            *self.console.bug.borrow_mut() = Some((path, line, why));
            self.editor.update(cx, |e, cx| e.refresh(cx));
        }
        self.bug_watch = None;
    }

    /// 🧪 Runs only the tests related to the changed files (vitest / jest), or `npm test`.
    fn run_changed_tests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let changed = self.git.read(cx).changed_paths();
        let pkg = std::fs::read_to_string(root.join("package.json")).unwrap_or_default();
        let Some((prog, args)) = crate::model::changed_tests::test_command(&pkg, &changed) else {
            window.push_notification(t(LANG, "tests.none"), cx);
            return;
        };
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(&prog).args(&args).current_dir(&root);
        self.output.lock().unwrap().clear();
        self.output.lock().unwrap().push_bytes(format!("$ {prog} {}\n", args.join(" ")).as_bytes());
        self.spawn_output(cmd, OutputKind::Process, cx);
        self.show_output = true;
        self.set_bottom(BottomTab::Output, cx);
        cx.notify();
    }

    /// Ayuda → Acerca de ZeusCode: the version, the license and where to give feedback.
    fn show_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self;
        window.open_alert_dialog(cx, |dialog, _, _| {
            dialog
                .title(format!("ZeusCode {}", env!("CARGO_PKG_VERSION")))
                .description(t(LANG, "help.about_text"))
                .close_button(true)
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .w_full()
                        .child(Button::new("about-repo").ghost().label("GitHub").on_click(|_, _, cx| cx.open_url(crate::model::report::REPO)))
                        .child(Button::new("about-ok").primary().label("OK").on_click(|_, window, cx| window.close_dialog(cx))),
                )
        });
    }

    /// The project switcher and Ctrl+K: open another recent project.
    fn switch_project(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if folder.is_dir() {
            self.open_folder(folder, window, cx);
        } else {
            window.push_notification(tf(LANG, "project.gone", &[("path", &folder.to_string_lossy())]), cx);
        }
    }

    /// 🔀 A PR (number, URL or branch) next to the code; the same one again closes it.
    pub(crate) fn show_pr(&mut self, target: String, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::pr_side::{PrSide, PrSideEvent};
        let Some(root) = self.root.clone() else { return };
        if self.pr_side.as_ref().is_some_and(|p| p.read(cx).target() == target) {
            self.pr_side = None;
            cx.notify();
            return;
        }
        let view = cx.new(|cx| PrSide::new(root, target, cx));
        self._overlay_subs.insert(
            "pr-side",
            cx.subscribe_in(&view, window, |this, _, ev: &PrSideEvent, window, cx| {
                match ev {
                    PrSideEvent::OpenFile(path) => {
                        this.diff = None;
                        this.commit_view = None;
                        this.open_file(path.clone(), window, cx);
                    }
                    PrSideEvent::Close => this.pr_side = None,
                }
                cx.notify();
            }),
        );
        self.pr_side = Some(view);
        cx.notify();
    }

    /// 🔀 The PR assistant, in the center.
    fn open_pr_assistant(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::pr_view::{PrEvent, PrView};
        let Some(root) = self.root.clone() else { return };
        let view = cx.new(|cx| PrView::new(root, branch, window, cx));
        self._overlay_subs.insert(
            "pr",
            cx.subscribe_in(&view, window, |this, _, ev: &PrEvent, window, cx| {
                if let PrEvent::Created(url) = ev {
                    window.push_notification(tf(LANG, "git.pr_created", &[("url", url)]), cx);
                    cx.open_url(url);
                    this.git.update(cx, |g, cx| g.refresh(cx));
                }
                this.pr_view = None;
                cx.notify();
            }),
        );
        self.pr_view = Some(view);
        cx.notify();
    }

    /// Ver → Componentes; `wanted` (from the installer or a "Descargar" button) starts downloading
    /// the ones that are missing.
    pub fn open_components(&mut self, wanted: Vec<crate::model::components::Component>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::components_view::{ComponentsEvent, ComponentsView};
        let view = match self.components.clone() {
            Some(v) => v,
            None => {
                let v = cx.new(ComponentsView::new);
                self._overlay_subs.insert(
                    "components",
                    cx.subscribe_in(&v, window, |this, _, ev: &ComponentsEvent, window, cx| {
                        match ev {
                            ComponentsEvent::Close => this.components = None,
                            ComponentsEvent::InstallClaude => {
                                this.open_terminal(window, cx);
                                this.terminals[this.active_term].update(cx, |t, cx| t.type_text(zeus_agent::setup::claude_install_line(), cx));
                            }
                            ComponentsEvent::FixPractices(keys) => {
                                let items: Vec<String> = keys.iter().map(|k| format!("- {}", t(LANG, k))).collect();
                                let ask = tf(LANG, "practices.ask", &[("items", &items.join("\n"))]);
                                this.components = None;
                                this.ask_chat(ask, window, cx);
                            }
                            ComponentsEvent::Installed(c) => {
                                if matches!(c, crate::model::components::Component::Node) && this.assistant_open {
                                    this.recheck_assistant(window, cx);
                                }
                                this.git.update(cx, |g, cx| g.refresh(cx));
                            }
                        }
                        cx.notify();
                    }),
                );
                self.components = Some(v.clone());
                v
            }
        };
        let root = self.root.clone();
        view.update(cx, |v, cx| {
            v.set_project(root, cx);
            v.want(wanted, cx);
        });
        cx.notify();
    }

    /// Ctrl + / Ctrl − / Ctrl 0 (and Ctrl + wheel): the Map when it is open, otherwise the code.
    fn zoom(&mut self, z: Zoom, cx: &mut Context<Self>) {
        if self.map_open {
            self.map.update(cx, |m, cx| m.zoom(z, cx));
            return;
        }
        let now = self.settings.font_size.unwrap_or_else(|| f32::from(cx.theme().mono_font_size));
        let size = code_zoom(now, z);
        self.settings.font_size = (z != Zoom::Reset).then_some(size);
        let _ = self.settings.save(&settings_dir());
        gpui_kit::component::Theme::global_mut(cx).mono_font_size = px(size);
        cx.notify();
    }

    /// A wheel or pinch amount (in steps, see `ZoomGesture`): applies the whole steps it adds up to.
    fn zoom_by(&mut self, steps: f32, cx: &mut Context<Self>) {
        let n = self.zoom_gesture.feed(steps);
        let z = if n > 0 { Zoom::In } else { Zoom::Out };
        for _ in 0..n.unsigned_abs() {
            self.zoom(z, cx);
        }
    }

    /// Ctrl+B: fold or unfold the left panel.
    fn on_toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.left_open = !self.left_open;
        cx.notify();
    }

    /// Ctrl+J: open or close the bottom panel (output / terminal).
    fn on_toggle_bottom_panel(&mut self, _: &ToggleBottomPanel, window: &mut Window, cx: &mut Context<Self>) {
        self.show_output = !self.show_output;
        if !self.show_output {
            self.bottom_max = false;
            self.hide_terminals(cx);
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom(Zoom::In, cx);
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom(Zoom::Out, cx);
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom(Zoom::Reset, cx);
    }

    fn on_find_in_project(&mut self, _: &FindInProject, window: &mut Window, cx: &mut Context<Self>) {
        self.left = LeftTab::Search;
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Keeps the editor text of the tab we are leaving, so switching tabs never loses edits.
    fn stash_active(&mut self, cx: &mut Context<Self>) {
        if self.tabs.active().is_some() {
            // The server must have the latest text of the tab we are leaving.
            let text = self.editor.read(cx).text().to_string();
            self.lsp.flush(&text);
        }
        if let Some(tab) = self.tabs.active() {
            if tab.dirty {
                self.unsaved.insert(tab.path.clone(), self.editor.read(cx).text().to_string());
            } else {
                self.unsaved.remove(&tab.path);
            }
        }
    }

    fn show_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active().cloned() else {
            self.editor.update(cx, |e, cx| e.set_value("", window, cx));
            return;
        };
        let text = if tab.dirty { self.unsaved.get(&tab.path).cloned() } else { None }.unwrap_or(tab.saved_text.clone());
        let lang = highlight_name(&tab.path);
        if let Some(root) = self.root.clone() {
            if let Some(tool) = self.lsp.activate(&tab.path, &text, &root) {
                self.run_state = RunState::Failed(tf(LANG, "lsp.missing", &[("tool", &tool)]));
            }
        }
        *self.console.active.borrow_mut() = Some(tab.path.clone());
        self.console_lines = text.lines().count();
        self.loading_tab = true;
        self.editor.update(cx, |e, cx| {
            e.set_highlighter(lang.to_string(), cx);
            e.set_value(text, window, cx);
        });
        self.loading_tab = false;
        self.apply_marks(cx);
        self.sync_debug_marks(cx);
        self.editor.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Writes the files in `only` (or every dirty tab). Returns true when nothing failed;
    /// failed files stay dirty with their text kept, and the status bar names them.
    fn save_tabs(&mut self, only: Option<&Path>, cx: &mut Context<Self>) -> bool {
        self.stash_active(cx);
        let unsaved = &self.unsaved;
        let failed = self.tabs.save_dirty(
            |p| if only.is_none_or(|o| o == p) { unsaved.get(p).cloned() } else { None },
            |p, text| std::fs::write(p, text),
        );
        let failed: Vec<PathBuf> = failed.into_iter().filter(|p| only.is_none_or(|o| o == p)).collect();
        let still_dirty: Vec<PathBuf> = self.tabs.tabs().iter().filter(|t| t.dirty).map(|t| t.path.clone()).collect();
        self.unsaved.retain(|p, _| still_dirty.contains(p));
        if let Some(active) = self.tabs.active().map(|t| t.path.clone()) {
            if !still_dirty.contains(&active) {
                self.lsp.did_save(&active);
            }
        }
        if !failed.is_empty() {
            let names: Vec<String> =
                failed.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
            self.run_state = RunState::Failed(tf(LANG, "save.failed_files", &[("files", &names.join(", "))]));
        }
        cx.notify();
        failed.is_empty()
    }

    fn save_all(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_tabs(None, cx)
    }

    fn on_save(&mut self, _: &SaveFile, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.tabs.active().map(|t| t.path.clone()) {
            self.save_tabs(Some(&path), cx);
            self.git.update(cx, |g, cx| g.refresh(cx));
            if path.file_name().is_some_and(|n| n == "package.json") {
                self.scripts = std::fs::read_to_string(&path).map(|p| package_scripts(&p)).unwrap_or_default();
                if !self.script.as_ref().is_some_and(|s| self.scripts.contains(s)) {
                    self.script = self.scripts.first().cloned();
                }
            }
        }
    }

    // ---------- git ----------

    fn open_diff(&mut self, path: String, staged: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let p = path.clone();
            let lines = cx
                .background_executor()
                .spawn(async move { zeus_git::diff(&SystemRunner::default(), &root, &p, staged) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match lines {
                Ok(lines) => {
                    let view = cx.new(|_| DiffView::new(path, lines));
                    this._overlay_subs.insert("diff", cx.subscribe_in(&view, window, |this, _, _: &CloseDiff, _, cx| {
                        this.diff = None;
                        cx.notify();
                    }));
                    this.diff = Some(view);
                    cx.notify();
                }
                Err(e) => window.push_notification(e.message(LANG), cx),
            });
        })
        .detach();
    }

    /// What the incoming commits change in one file (Git → Lo que viene).
    fn open_incoming_diff(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let p = path.clone();
            let lines = cx.background_executor().spawn(async move { zeus_git::incoming_file_diff(&SystemRunner::default(), &root, &p) }).await;
            let _ = this.update_in(cx, |this, window, cx| match lines {
                Ok(lines) => {
                    let view = cx.new(|_| DiffView::new(path, lines));
                    this._overlay_subs.insert("diff", cx.subscribe_in(&view, window, |this, _, _: &CloseDiff, _, cx| {
                        this.diff = None;
                        cx.notify();
                    }));
                    this.conflict_view = None;
                    this.diff = Some(view);
                    cx.notify();
                }
                Err(e) => window.push_notification(e.message(LANG), cx),
            });
        })
        .detach();
    }

    /// Opens a file with conflicts in the resolver (center).
    pub(super) fn open_conflict(&mut self, path: String, kind: zeus_git::MergeKind, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::conflict_view::{ConflictEvent, ConflictView};
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let (r, p) = (root.clone(), path.clone());
            let body = cx.background_executor().spawn(async move { crate::ui::conflict_view::load(&r, &p) }).await;
            let _ = this.update_in(cx, |this, window, cx| match body {
                Ok(body) => {
                    let view = cx.new(|_| ConflictView::new(root, path, kind, body));
                    this._overlay_subs.insert("conflict", cx.subscribe_in(&view, window, move |this, _, ev: &ConflictEvent, window, cx| match ev {
                        ConflictEvent::Close => {
                            this.conflict_view = None;
                            cx.notify();
                        }
                        ConflictEvent::Resolved { path, next } => {
                            window.push_notification(tf(LANG, "conflict.saved", &[("file", path)]), cx);
                            this.git.update(cx, |g, cx| g.conflict_resolved(cx));
                            this.reload_from_disk(window, cx);
                            match next.clone() {
                                Some(n) => this.open_conflict(n, kind, window, cx),
                                None => {
                                    this.conflict_view = None;
                                    this.left = LeftTab::Git;
                                    this.left_open = true;
                                }
                            }
                            cx.notify();
                        }
                        ConflictEvent::AskAi(prompt) => {
                            this.new_chat(window, cx);
                            this.assistant.update(cx, |p, cx| p.set_input_text(prompt, window, cx));
                        }
                        ConflictEvent::OpenInEditor(file) => this.open_file(file.clone(), window, cx),
                        ConflictEvent::Notify(msg) => window.push_notification(msg.clone(), cx),
                    }));
                    this.diff = None;
                    this.commit_view = None;
                    this.conflict_view = Some(view);
                    cx.notify();
                }
                Err(e) => window.push_notification(e.message(LANG), cx),
            });
        })
        .detach();
    }

    fn open_commit(&mut self, hash: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let r = root.clone();
            let detail = cx.background_executor().spawn(async move { zeus_git::commit_detail(&SystemRunner::default(), &r, &hash) }).await;
            let _ = this.update_in(cx, |this, window, cx| match detail {
                Ok(d) => {
                    let view = cx.new(|_| CommitView::new(root, d));
                    this._overlay_subs.insert("commit", cx.subscribe_in(&view, window, |this, _, _: &CloseCommit, _, cx| {
                        this.commit_view = None;
                        cx.notify();
                    }));
                    this.diff = None;
                    this.commit_view = Some(view);
                    cx.notify();
                }
                Err(e) => window.push_notification(e.message(LANG), cx),
            });
        })
        .detach();
    }

    fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let closing = self.tabs.tabs().get(ix).map(|t| t.path.clone());
        match self.tabs.close(ix) {
            CloseResult::Closed => {
                if let Some(p) = &closing {
                    self.lsp.closed_tab(p);
                }
                self.show_active_tab(window, cx)
            }
            CloseResult::NeedsConfirm => {
                let save = cx.entity();
                let discard = cx.entity();
                ask_unsaved(
                    window,
                    cx,
                    "dialog.unsaved_tab",
                    "dialog.save",
                    Rc::new(move |window, cx| {
                        save.update(cx, |this, cx| {
                            let Some(path) = this.tabs.tabs().get(ix).map(|t| t.path.clone()) else { return };
                            // Only close the tab once its file is really on disk.
                            if this.save_tabs(Some(&path), cx) {
                                this.tabs.force_close(ix);
                                this.lsp.closed_tab(&path);
                                this.show_active_tab(window, cx);
                            }
                        })
                    }),
                    Rc::new(move |window, cx| {
                        discard.update(cx, |this, cx| {
                            if let Some(path) = this.tabs.tabs().get(ix).map(|t| t.path.clone()) {
                                this.unsaved.remove(&path);
                                this.lsp.closed_tab(&path);
                            }
                            this.tabs.force_close(ix);
                            this.show_active_tab(window, cx);
                        })
                    }),
                );
            }
        }
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.active_index() {
            self.close_tab(ix, window, cx);
        }
    }

    fn on_open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = paths.await.ok().and_then(|r| r.ok()).flatten().and_then(|v| v.into_iter().next()) else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.open_folder(folder, window, cx));
        })
        .detach();
    }

    // ---------- diagnostics ----------

    /// Compile errors and live (LSP) errors of the active tab; a compile error wins on its line.
    fn apply_marks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.active().map(|t| t.path.clone()) else { return };
        let compile = match self.diag_root.as_ref().or(self.root.as_ref()) {
            Some(root) => marks_for(&path, root, &self.diagnostics),
            None => Vec::new(),
        };
        let rope = self.editor.read(cx).text().clone();
        let live = self.lsp.diagnostics_for(&path, &rope);
        let compile_lines: HashSet<u32> = compile.iter().map(|m| m.line0).collect();
        self.editor.update(cx, |state, cx| {
            if let Some(set) = state.diagnostics_mut() {
                set.clear();
                set.extend(compile.into_iter().map(|m| {
                    EditorDiagnostic::new(Position::new(m.line0, m.col0)..Position::new(m.line0, m.end_col0), m.message)
                        .with_severity(editor_severity(m.severity))
                }));
                set.extend(live.into_iter().filter(|m| !compile_lines.contains(&m.line0)).map(|m| {
                    EditorDiagnostic::new(Position::new(m.line0, m.col0)..Position::new(m.end_line0, m.end_col0), m.message)
                        .with_severity(live_severity(m.severity))
                }));
            }
            cx.notify();
        });
    }

    fn lsp_tick(&mut self, cx: &mut Context<Self>) {
        // A Pico or other connected board gives the sketch server its headers until a compile saves one.
        let board = match self.port_choice() {
            PortChoice::One(p) => zeus_board::default_fqbn(&p),
            _ => None,
        };
        self.lsp.set_board(board);
        if self.lsp.change_due() {
            let text = self.editor.read(cx).text().to_string();
            self.lsp.sync(&text);
        }
        if self.lsp.take_diagnostics_update() {
            self.apply_marks(cx);
        }
        if self.lsp.take_closed() {
            self.run_state = RunState::Failed(t(LANG, "lsp.closed"));
            cx.notify();
        }
        self.lsp_ticks = self.lsp_ticks.wrapping_add(1);
        if self.lsp_ticks.is_multiple_of(100) {
            self.lsp.tick_idle();
        }
    }

    // ---------- usage ----------

    fn apply_usage(
        &mut self,
        samples: Vec<crate::model::usage::ProcSample>,
        dev_server: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pairs: Vec<(u32, Option<u32>)> = samples.iter().map(|s| (s.pid, s.parent)).collect();
        self.our_pids = crate::model::servers::descendants(UsageMonitor::root(), &pairs);
        self.lsp.set_dev_running(dev_server);
        let mut labels = HashMap::new();
        labels.insert(UsageMonitor::root(), t(LANG, "usage.editor"));
        if let Some(child) = self.output_child.as_ref() {
            let key = if self.output_kind == OutputKind::Serial { "usage.serial" } else { "usage.process" };
            labels.insert(child.id(), t(LANG, key));
        }
        let term_pids: Vec<u32> = self.terminals.iter().filter_map(|term| term.read(cx).pid()).collect();
        for (i, term) in self.terminals.iter().enumerate() {
            if let Some(pid) = term.read(cx).pid() {
                labels.insert(pid, format!("{} {}", t(LANG, "usage.terminal"), i + 1));
            }
        }
        if !term_pids.is_empty() {
            // ConPTY's host processes belong to the terminals.
            let root = UsageMonitor::root();
            for s in samples.iter().filter(|s| s.parent == Some(root) && s.name.eq_ignore_ascii_case("conhost.exe")) {
                labels.insert(s.pid, t(LANG, "usage.terminal_host"));
            }
        }
        for (pid, lang) in self.lsp.servers() {
            let name = match lang {
                LanguageId::Arduino => "Arduino",
                LanguageId::TypeScript | LanguageId::JavaScript => "JS/TS",
            };
            labels.insert(pid, tf(LANG, "usage.lsp", &[("lang", name)]));
        }
        for pid in self.agent_pids() {
            labels.insert(pid, t(LANG, "ai.usage_label"));
        }
        let watch = self.output_child.as_ref().filter(|_| self.output_kind == OutputKind::Process).map(|c| c.id());
        for name in self.usage.update(&samples, &labels, watch, std::time::Instant::now()) {
            window.push_notification(tf(LANG, "usage.high_cpu", &[("name", &name)]), cx);
        }
        cx.notify();
    }

    /// The JS/TS live errors switch; remembered across sessions.
    fn set_ts_live_off(&mut self, off: bool, cx: &mut Context<Self>) {
        if self.settings.ts_live_off == off {
            return;
        }
        self.settings.ts_live_off = off;
        let _ = self.settings.save(&settings_dir());
        self.lsp.set_ts_off(self.settings.ts_live_off);
        if !off {
            self.restart_live_errors(cx);
        }
        cx.notify();
    }

    /// Reanudar: live errors run again even while Next/Vite is up (until it stops).
    fn resume_live_errors(&mut self, cx: &mut Context<Self>) {
        self.lsp.resume_during_dev();
        self.restart_live_errors(cx);
        cx.notify();
    }

    /// Starts the open file's server now, instead of waiting for the next keystroke.
    fn restart_live_errors(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_string();
        self.lsp.sync(&text);
    }

    /// Detener in the usage panel: the program/serial monitor, or a language server.
    fn stop_usage(&mut self, pid: u32, cx: &mut Context<Self>) {
        if self.output_child.as_ref().is_some_and(|c| c.id() == pid) {
            self.stop_output();
        } else if let Some(term) = self.terminals.iter().find(|term| term.read(cx).pid() == Some(pid)).cloned() {
            term.update(cx, |t, cx| {
                t.kill();
                cx.notify();
            });
        } else {
            self.lsp.stop_server(pid);
        }
        cx.notify();
    }

    fn render_usage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut stoppable: Vec<u32> = self.lsp.servers().into_iter().map(|(pid, _)| pid).collect();
        stoppable.extend(self.output_child.as_ref().map(|c| c.id()));
        stoppable.extend(self.terminals.iter().filter_map(|term| term.read(cx).pid()));
        let mut table = v_flex().gap_1().w(px(380.)).child(div().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "usage.title")));
        for row in &self.usage.rows {
            let pid = row.pid;
            table = table.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().child(row.label.clone()))
                    .child(div().w(px(56.)).child(format!("{:.0}%", self.usage.machine_cpu(row))))
                    .child(div().w(px(64.)).child(format!("{} MB", row.ram_mb)))
                    .child(div().w(px(72.)).when(stoppable.contains(&pid), |d| {
                        d.child(
                            Button::new(("usage-stop", pid as usize))
                                .danger()
                                .xsmall()
                                .label(t(LANG, "usage.stop"))
                                .on_click(cx.listener(move |this, _, _, cx| this.stop_usage(pid, cx))),
                        )
                    })),
            );
        }
        // The button sets the value it shows ("Apagar" → off), so a repeated click event can't undo it.
        let turn_off = !self.settings.ts_live_off;
        let live = self.lsp.ts_live();
        let (state, action) = match live {
            TsLive::On => (t(LANG, "usage.ts_on"), t(LANG, "usage.turn_off")),
            TsLive::Off => (t(LANG, "usage.ts_off"), t(LANG, "usage.turn_on")),
            TsLive::PausedForDevServer => (t(LANG, "usage.ts_paused"), t(LANG, "usage.resume")),
        };
        table = table.child(
            h_flex()
                .gap_2()
                .items_center()
                .pt_2()
                .child(div().flex_1().child(format!("{}: {state}", t(LANG, "usage.ts_live"))))
                .child(
                    Button::new("ts-live-toggle")
                        .ghost()
                        .xsmall()
                        .label(action)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if live == TsLive::PausedForDevServer {
                                this.resume_live_errors(cx);
                            } else {
                                this.set_ts_live_off(turn_off, cx);
                            }
                        })),
                )
                // While paused, Apagar is still there, beside Reanudar.
                .when(live == TsLive::PausedForDevServer, |row| {
                    row.child(Button::new("ts-live-off").ghost().xsmall().label(t(LANG, "usage.turn_off")).on_click(cx.listener(|this, _, _, cx| this.set_ts_live_off(true, cx))))
                }),
        );
        Popover::new("usage")
            .trigger(Button::new("usage-btn").ghost().xsmall().text_color(cx.theme().yellow).label(self.usage.bar_text()))
            .child(table)
    }

    /// Everything ZeusCode started stops with it (program, serial monitor, language servers).
    fn shutdown(&mut self) {
        if let Some(stop) = self.console_stop.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.stop_output();
        self.lsp.stop_all();
        self.stop_all_agents();
        // The terminal's shell stops when its view drops (TerminalSession::drop → kill_tree).
    }

    // ---------- bottom panel ----------

    /// ⤢ / ⤡: the bottom panel takes the whole center, or goes back to its saved height.
    fn on_toggle_bottom_max(&mut self, _: &ToggleBottomMax, _: &mut Window, cx: &mut Context<Self>) {
        self.bottom_max = !self.bottom_max;
        if self.bottom_max {
            self.show_output = true;
        }
        cx.notify();
    }

    /// Called when a drag of the editor/bottom divider ends: remember the height.
    fn bottom_resized(&mut self, sizes: &[Pixels], container: Pixels) {
        if self.bottom_max || sizes.len() < 2 {
            return;
        }
        let h = crate::model::import::clamp_bottom_height(f32::from(sizes[1]), f32::from(container));
        if self.settings.bottom_height.is_none_or(|old| (old - h).abs() > 4.) {
            self.settings.bottom_height = Some(h);
            let _ = self.settings.save(&settings_dir());
        }
    }

    fn set_bottom(&mut self, tab: BottomTab, cx: &mut Context<Self>) {
        self.bottom = tab;
        if tab != BottomTab::Terminal {
            self.hide_terminals(cx);
        }
        cx.notify();
    }

    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_output = true;
        self.bottom = BottomTab::Terminal;
        self.hide_terminals(cx);
        self.terminals[self.active_term].update(cx, |t, cx| t.show(window, cx));
        cx.notify();
    }

    /// Opens the terminal on screen and runs `line` there (Connect to GitHub card).
    fn run_in_terminal(&mut self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_terminal(window, cx);
        self.terminals[self.active_term].update(cx, |t, cx| t.run_line(&line, cx));
    }

    fn hide_terminals(&mut self, cx: &mut Context<Self>) {
        for term in &self.terminals {
            term.update(cx, |t, _| t.hide());
        }
    }

    /// "+": another shell in the project folder.
    fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = self.root.clone().unwrap_or_else(std::env::temp_dir);
        self.terminals.push(cx.new(|cx| TerminalView::new(cwd, cx)));
        self.active_term = self.terminals.len() - 1;
        self.open_terminal(window, cx);
    }

    fn switch_terminal(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.terminals.len() {
            self.active_term = ix;
            self.open_terminal(window, cx);
        }
    }

    /// "×": stops the terminal on screen; the last one is replaced by a fresh (not started) one.
    fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closing = self.terminals.remove(self.active_term);
        closing.update(cx, |t, _| t.kill());
        if self.terminals.is_empty() {
            let cwd = self.root.clone().unwrap_or_else(std::env::temp_dir);
            self.terminals.push(cx.new(|cx| TerminalView::new(cwd, cx)));
            self.active_term = 0;
            self.show_output = false;
            cx.notify();
            return;
        }
        self.active_term = self.active_term.min(self.terminals.len() - 1);
        self.open_terminal(window, cx);
    }

    /// Ctrl+`: open the terminal, or hide the panel when the terminal is already showing.
    fn on_toggle_terminal(&mut self, _: &ToggleTerminal, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_output && self.bottom == BottomTab::Terminal {
            self.show_output = false;
            self.bottom_max = false;
            self.hide_terminals(cx);
            self.focus_handle.focus(window, cx);
            cx.notify();
        } else {
            self.open_terminal(window, cx);
        }
    }

    fn go_to_first_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(err), Some(root)) = (first_error(&self.diagnostics).cloned(), self.diag_root.clone().or(self.root.clone())) else { return };
        self.open_file(source_path(&err.path, &root), window, cx);
        let pos = Position::new(err.line.saturating_sub(1), err.column.saturating_sub(1));
        self.editor.update(cx, |e, cx| e.set_cursor_position(pos, window, cx));
    }

    // ---------- boards and ▶ ----------

    fn refresh_ports(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async move {
            let system = SystemRunner { tool_dirs: tool_dirs() };
            let data = board_data_dir();
            list_ports(&ArduinoCli::new(&system, &data))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(ports) => {
                        this.board_error = None;
                        if this.selected_port.as_ref().is_none_or(|s| !ports.iter().any(|p| &p.address == s)) {
                            this.selected_port = (ports.len() == 1).then(|| ports[0].address.clone());
                        }
                        this.ports = ports;
                    }
                    Err(e) => this.board_error = Some(e.message(LANG)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn port_choice(&self) -> PortChoice {
        match self.selected_port.as_ref().and_then(|s| self.ports.iter().find(|p| &p.address == s)) {
            Some(p) => PortChoice::One(p.clone()),
            None => choose_port(self.ports.clone()),
        }
    }

    fn on_run(&mut self, _: &Run, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx);
    }

    fn run(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        // Save every open file before compiling (other tabs may hold .h edits); stop if one fails.
        if !self.save_all(cx) {
            return;
        }
        let active = self.tabs.active().map(|t| t.path.clone());
        // A sketch inside a bigger folder: ▶ works on the sketch of the open .ino.
        let (root, kind) = match active.as_ref().and_then(|f| f.parent()) {
            Some(dir) if language_for(active.as_deref().unwrap_or(&root)) == Some(LanguageId::Arduino)
                && project_kind(dir) == ProjectKind::Sketch =>
            {
                (dir.to_path_buf(), ProjectKind::Sketch)
            }
            _ => (root, self.kind),
        };
        if self.bar().kind == BarKind::Node {
            if let Some(script) = self.script.clone().filter(|_| kind == ProjectKind::Node) {
                self.run_node(root, Some(script), None, cx);
                cx.notify();
                return;
            }
        }
        let pkg = std::fs::read_to_string(root.join("package.json")).ok();
        match plan_run(kind, self.port_choice(), active.as_deref(), pkg.as_deref()) {
            RunPlan::Upload { port } => self.upload(root, port, cx),
            RunPlan::PickBoard(_) => self.run_state = RunState::Failed(t(LANG, "run.pick_board")),
            RunPlan::NoBoard => {
                self.run_state = RunState::Failed(t(LANG, "board.none"));
                self.refresh_ports(cx);
            }
            RunPlan::CompileOnly => {
                self.compile_only(root, cx);
                self.refresh_ports(cx);
            }
            RunPlan::RunNode { script, file } => self.run_node(root, script, file, cx),
            RunPlan::Nothing => {}
        }
        cx.notify();
    }

    fn compile_only(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if !self.guard.try_start() {
            return;
        }
        self.run_state = RunState::Compiling;
        self.diagnostics.clear();
        self.diag_root = Some(root.clone());
        self.apply_marks(cx);
        let fqbn = compile_only_fqbn(ProjectPrefs::load(&root).fqbn.as_deref());
        let task = cx.background_spawn(async move {
            let system = SystemRunner { tool_dirs: tool_dirs() };
            let data = board_data_dir();
            compile(&ArduinoCli::new(&system, &data), &root, &fqbn)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.guard.finish();
                if let Err(BoardError::Compile(diags)) = &result {
                    this.diagnostics = diags.clone();
                    this.apply_marks(cx);
                }
                this.run_state = compile_only_text(&result, LANG);
                cx.notify();
            });
        })
        .detach();
    }

    fn upload(&mut self, root: PathBuf, port: DetectedPort, cx: &mut Context<Self>) {
        if !self.guard.try_start() {
            return;
        }
        if self.coordinator.before_upload(&port.address) {
            self.stop_output();
        }
        self.run_state = RunState::Compiling;
        self.diagnostics.clear();
        self.diag_root = Some(root.clone());
        self.apply_marks(cx);
        let task = cx.background_spawn(async move {
            let system = SystemRunner { tool_dirs: tool_dirs() };
            let data = board_data_dir();
            compile_and_upload(&ArduinoCli::new(&system, &data), &root, &port)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.guard.finish();
                if let Err(BoardError::Compile(diags)) = &result {
                    this.diagnostics = diags.clone();
                    this.apply_marks(cx);
                }
                this.run_state = outcome_text(&result, LANG);
                if let Some(port) = this.coordinator.after_upload() {
                    this.start_serial(port, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- output: serial monitor and Node processes ----------

    fn stop_output(&mut self) {
        if let Some(mut child) = self.output_child.take() {
            // `cmd /C npm run dev` → kill the whole tree, or node keeps the port and the pipes.
            let mut kill = Command::new("taskkill");
            kill.args(kill_tree_args(child.id()));
            no_console_window(&mut kill);
            let _ = kill.output();
            let _ = child.kill();
            let _ = child.wait();
        }
        if self.output_kind == OutputKind::Serial {
            self.coordinator.closed();
        }
    }

    fn spawn_output(&mut self, mut cmd: Command, kind: OutputKind, cx: &mut Context<Self>) {
        self.stop_output();
        no_console_window(&mut cmd);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            self.run_state = RunState::Failed(t(LANG, "tool.missing").replace("{tool}", &format!("{cmd:?}")));
            return;
        };
        zeus_core::job::adopt(child.id());
        self.last_exit = None;
        // A fresh buffer: reader threads of a previous run can never write into this one.
        self.output = Arc::new(Mutex::new(SerialBuffer::default()));
        for pipe in [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)]
            .into_iter()
            .flatten()
        {
            let out = self.output.clone();
            std::thread::spawn(move || {
                let mut pipe = pipe;
                let mut buf = [0u8; 1024];
                while let Ok(n) = pipe.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    out.lock().unwrap().push_bytes(&buf[..n]);
                }
            });
        }
        self.output_child = Some(child);
        self.output_kind = kind;
        self.show_output = true;
        self.set_bottom(BottomTab::Output, cx);
        // Repaint while the process runs.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let alive = this
                .update(cx, |this, cx| {
                    cx.notify();
                    let status = this.output_child.as_mut().map(|c| c.try_wait());
                    let alive = matches!(status, Some(Ok(None)));
                    if let Some(Ok(Some(s))) = status {
                        this.last_exit = Some(s.success());
                    } else if matches!(status, Some(Err(_))) {
                        this.last_exit = Some(false);
                    }
                    if !alive && this.output_kind == OutputKind::Process {
                        this.run_state = RunState::Done(t(LANG, "run.finished"));
                    }
                    alive
                })
                .unwrap_or(false);
            if !alive {
                break;
            }
        })
        .detach();
    }

    fn start_serial(&mut self, port: String, cx: &mut Context<Self>) {
        let mut cmd = Command::new(find_tool("arduino-cli"));
        cmd.args(monitor_command(&port, self.baud, &board_data_dir()));
        self.spawn_output(cmd, OutputKind::Serial, cx);
        self.coordinator.opened(&port);
    }

    fn toggle_serial(&mut self, cx: &mut Context<Self>) {
        // The port belongs to the upload while ▶ runs; a second arduino-cli would break it.
        if self.guard.is_busy() {
            return;
        }
        if self.output_child.is_some() && self.output_kind == OutputKind::Serial {
            self.stop_output();
            cx.notify();
            return;
        }
        if let PortChoice::One(p) = self.port_choice() {
            self.start_serial(p.address, cx);
        } else {
            self.run_state = RunState::Failed(t(LANG, "board.none"));
        }
        cx.notify();
    }

    fn run_node(&mut self, root: PathBuf, script: Option<String>, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let hooked = console_hooked(script.as_deref());
        let mut cmd = Command::new("cmd");
        match (script, file) {
            (Some(s), _) => cmd.args(["/C", "npm", "run", &s]),
            (None, Some(f)) if language_for(&f) == Some(LanguageId::TypeScript) => {
                cmd.args(["/C", "npx", "--yes", "tsx"]).arg(f)
            }
            (None, Some(f)) => cmd.args(["/C", "node"]).arg(f),
            (None, None) => return,
        };
        cmd.current_dir(&root);
        let console_file = if hooked { self.console_env(&mut cmd) } else { None };
        self.spawn_output(cmd, OutputKind::Process, cx);
        self.run_state = RunState::Done(t(LANG, "run.node_started"));
        if let Some(f) = console_file {
            self.start_console(f, root, cx);
        }
    }

    /// NODE_OPTIONS with the console hook and the file it writes to; `None` if the hook can't be installed.
    fn console_env(&mut self, cmd: &mut Command) -> Option<PathBuf> {
        let hook = install_hook(&local_app_data().join("ZeusCode").join("tools")).ok()?;
        static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n == 0 {
            // Left behind by a ZeusCode that crashed.
            for old in old_console_files(&std::env::temp_dir(), std::process::id()) {
                let _ = std::fs::remove_file(old);
            }
        }
        let file = std::env::temp_dir().join(format!("zeus-console-{}-{n}.ndjson", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let existing = std::env::var("NODE_OPTIONS").ok();
        cmd.env("NODE_OPTIONS", node_options(existing.as_deref(), &hook));
        cmd.env("ZEUS_CONSOLE_FILE", &file);
        Some(file)
    }

    /// A new run: old values go away and the new ones appear live, next to their lines.
    fn start_console(&mut self, file: PathBuf, root: PathBuf, cx: &mut Context<Self>) {
        if let Some(stop) = self.console_stop.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.console.store.borrow_mut().clear();
        self.editor.update(cx, |e, cx| e.refresh(cx));
        let stop = Arc::new(AtomicBool::new(false));
        self.console_stop = Some(stop.clone());
        let rx = tail(file.clone(), stop.clone());
        cx.spawn(async move |this, cx| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let mut chunk = String::new();
                while let Ok(c) = rx.try_recv() {
                    chunk.push_str(&c);
                }
                if chunk.is_empty() {
                    continue;
                }
                let r = root.clone();
                let lines = cx.background_executor().spawn(async move { parse_ndjson(&chunk, &r) }).await;
                if lines.is_empty() {
                    continue;
                }
                let alive = this.update(cx, |this, cx| {
                    let mut store = this.console.store.borrow_mut();
                    for l in lines {
                        store.push(l);
                    }
                    drop(store);
                    this.editor.update(cx, |e, cx| e.refresh(cx));
                });
                if alive.is_err() {
                    break;
                }
            }
            let _ = std::fs::remove_file(&file);
        })
        .detach();
    }

    /// Editing a line drops its value; adding or removing lines drops the file's values (they'd be
    /// next to the wrong lines until the next run).
    fn console_edited(&mut self, editor: &Entity<EditorState>, text: &str, cx: &mut Context<Self>) {
        let lines = text.lines().count();
        let before = std::mem::replace(&mut self.console_lines, lines);
        if self.loading_tab || self.console.store.borrow().is_empty() {
            return;
        }
        let Some(file) = self.console.active.borrow().clone() else { return };
        // Editing the file drops its 🐞 note (it may be next to the wrong line now).
        if self.console.bug.borrow().as_ref().is_some_and(|(p, _, _)| p == &file) {
            *self.console.bug.borrow_mut() = None;
        }
        if lines != before {
            self.console.store.borrow_mut().clear_file(&file);
        } else {
            let row = editor.read(cx).cursor_position().line + 1;
            self.console.store.borrow_mut().clear_line(&file, row);
        }
    }

    // ---------- theme ----------

    fn set_appearance(&mut self, appearance: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.appearance = appearance;
        self.settings.theme = None;
        theme::apply(&self.settings, Some(window), cx);
        let _ = self.settings.save(&settings_dir());
    }

    /// Reads another editor's settings and shows what would change (nothing is applied yet).
    fn prepare_import(&mut self, src: crate::model::import::ImportSource, cx: &mut Context<Self>) {
        use crate::model::import::{match_theme, read_prefs};
        let editor = src.kind.label();
        let Some(prefs) = std::fs::read_to_string(&src.path).ok().and_then(|t| read_prefs(src.kind, &t)) else { return };
        let names: Vec<String> = theme::names(cx).iter().map(|n| n.to_string()).collect();
        let theme = prefs.theme_hint.as_deref().and_then(|h| match_theme(h, &names));
        let mode_key = |a: Appearance| match a {
            Appearance::System => "theme.system",
            Appearance::Light => "theme.light",
            Appearance::Dark => "theme.dark",
        };
        let mut parts = Vec::new();
        match (&theme, &prefs.theme_hint, prefs.appearance) {
            (Some(name), _, _) => parts.push(tf(LANG, "import.theme", &[("name", name)])),
            (None, Some(hint), Some(a)) => parts.push(tf(LANG, "import.theme_fallback", &[("mode", &t(LANG, mode_key(a))), ("hint", hint)])),
            (None, None, Some(a)) => parts.push(tf(LANG, "import.theme", &[("name", &t(LANG, mode_key(a)))])),
            _ => {}
        }
        let font_size = prefs.font_size.map(|f| f.clamp(10., 32.));
        if let Some(f) = font_size {
            parts.push(tf(LANG, "import.font", &[("size", &f.to_string())]));
        }
        let text = if parts.is_empty() {
            tf(LANG, "import.nothing", &[("editor", editor)])
        } else {
            tf(LANG, "import.preview", &[("editor", editor), ("changes", &parts.join(" · "))])
        };
        self.pending_import = Some(PendingImport { text, appearance: prefs.appearance, theme, font_size });
        cx.notify();
    }

    fn apply_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pending_import.take() else { return };
        if let Some(a) = p.appearance {
            self.settings.appearance = a;
        }
        if p.appearance.is_some() || p.theme.is_some() {
            self.settings.theme = p.theme;
        }
        if p.font_size.is_some() {
            self.settings.font_size = p.font_size;
        }
        theme::apply(&self.settings, Some(window), cx);
        let _ = self.settings.save(&settings_dir());
        cx.notify();
    }

    /// Archivo · Ver · Git, at the top of the window.
    fn render_menu_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Label and shortcut come from the command registry; a click runs the command.
        fn entry(v: &Entity<Workspace>, id: CommandId) -> PopupMenuItem {
            let s = command_spec(id);
            let label = match s.shortcut {
                Some(k) => format!("{}    {k}", t(LANG, s.label_key)),
                None => t(LANG, s.label_key),
            };
            let v = v.clone();
            PopupMenuItem::new(label).on_click(move |_, window, cx| v.update(cx, |this, cx| this.run_command(id, window, cx)))
        }
        let file_view = cx.entity();
        let saved_recents = self.settings.recent_folders.clone();
        let new_project = self.command_available(CommandId::NewProject, cx);
        let file_menu = Button::new("menu-file").ghost().small().label(t(LANG, "menu.file")).dropdown_menu(move |menu, _, _| {
            // Checked only when the menu opens, never on every frame (a gone USB drive can be slow).
            let recents: Vec<String> = saved_recents.iter().filter(|f| Path::new(f).is_dir()).cloned().collect();
            let v = file_view.clone();
            let mut menu = menu.item(entry(&v, CommandId::OpenFolder));
            if new_project {
                menu = menu.item(entry(&v, CommandId::NewProject));
            }
            menu = menu.separator().label(t(LANG, "menu.recent"));
            if recents.is_empty() {
                menu = menu.item(PopupMenuItem::new(t(LANG, "menu.no_recent")).disabled(true));
            }
            for f in recents.iter() {
                let v = v.clone();
                let path = PathBuf::from(f);
                menu = menu.item(PopupMenuItem::new(f.clone()).on_click(move |_, window, cx| {
                    let f = path.clone();
                    v.update(cx, |this, cx| this.open_folder(f, window, cx));
                }));
            }
            menu.separator()
                .item(entry(&v, CommandId::Save))
                .item(entry(&v, CommandId::CloseTab))
                .separator()
                .item(entry(&v, CommandId::Quit))
        });
        let view_view = cx.entity();
        let map = self.command_available(CommandId::ToggleMap, cx);
        let view_menu = Button::new("menu-view").ghost().small().label(t(LANG, "menu.view")).dropdown_menu(move |menu, _, _| {
            let v = view_view.clone();
            let palette = {
                let v = v.clone();
                PopupMenuItem::new(format!("{}    Ctrl+Shift+P", t(LANG, "menu.palette")))
                    .on_click(move |_, window, cx| v.update(cx, |this, cx| this.on_open_palette(&OpenPalette, window, cx)))
            };
            let mut menu = menu
                .item(palette)
                .item(entry(&v, CommandId::FindInProject));
            if map {
                menu = menu.item(entry(&v, CommandId::ToggleMap));
            }
            menu = menu
                .separator()
                .item(entry(&v, CommandId::ToggleTerminal))
                .item(entry(&v, CommandId::MaximizeBottom))
                .item(entry(&v, CommandId::ToggleAssistant))
                .item(entry(&v, CommandId::Components))
                .item(entry(&v, CommandId::RunChangedTests))
                .separator()
                .item(entry(&v, CommandId::UiCalm))
                .item(entry(&v, CommandId::UiFocus))
                .separator();
            let sources = import_sources();
            if sources.is_empty() {
                menu = menu.item(PopupMenuItem::new(t(LANG, "import.none")).disabled(true));
            }
            for src in sources {
                let v = v.clone();
                let label = tf(LANG, "import.title", &[("editor", src.kind.label())]);
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let src = src.clone();
                    v.update(cx, |this, cx| this.prepare_import(src, cx));
                }));
            }
            menu
        });
        let git_view = cx.entity();
        let git_menu = Button::new("menu-git").ghost().small().label("Git").dropdown_menu(move |menu, _, _| {
            menu.item(entry(&git_view, CommandId::ConnectGitHub))
        });
        // The open project, with a green dot while its program runs; the list switches projects.
        let project_view = cx.entity();
        let recents_for_switch = self.settings.recent_folders.clone();
        let current = self.root.clone();
        let running = self.program_running();
        let name = current.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t(LANG, "project.none"));
        let project_menu = Button::new("menu-project")
            .ghost()
            .small()
            .label(format!("{} {name} ▾", if running { "🟢" } else { "📁" }))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.label(t(LANG, "project.switch"));
                for f in recents_for_switch.iter().filter(|f| Path::new(f).is_dir()) {
                    let p = PathBuf::from(f);
                    let is_current = current.as_ref() == Some(&p);
                    let v = project_view.clone();
                    let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
                    menu = menu.item(PopupMenuItem::new(label).checked(is_current).on_click(move |_, window, cx| {
                        if !is_current {
                            let p = p.clone();
                            v.update(cx, |this, cx| this.switch_project(p, window, cx));
                        }
                    }));
                }
                let v = project_view.clone();
                menu.separator().item(PopupMenuItem::new(t(LANG, "cmd.open_folder")).on_click(move |_, window, cx| v.update(cx, |this, cx| this.on_open_folder(&OpenFolder, window, cx))))
            });
        let help_view = cx.entity();
        let help_menu = Button::new("menu-help").ghost().small().label(t(LANG, "menu.help")).dropdown_menu(move |menu, _, _| {
            let v = help_view.clone();
            menu.item(PopupMenuItem::new(t(LANG, "help.report")).on_click(|_, _, cx| {
                let url = crate::model::report::bug_report_url(env!("CARGO_PKG_VERSION"), &crate::model::report::os_name(), &zeus_core::log::tail(60));
                cx.open_url(&url);
            }))
            .item(PopupMenuItem::new(t(LANG, "help.idea")).on_click(|_, _, cx| cx.open_url(&crate::model::report::idea_url())))
            .item(PopupMenuItem::new(t(LANG, "help.docs")).on_click(|_, _, cx| cx.open_url(crate::model::report::REPO)))
            .separator()
            .item(PopupMenuItem::new(t(LANG, "help.about")).on_click(move |_, window, cx| v.update(cx, |this, cx| this.show_about(window, cx))))
        });
        h_flex().w_full().px_1().gap_1().border_b_1().border_color(cx.theme().border).child(project_menu).child(file_menu).child(view_menu).child(git_menu).child(help_menu)
    }

    fn render_import_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let p = self.pending_import.as_ref()?;
        let can_apply = p.appearance.is_some() || p.theme.is_some() || p.font_size.is_some();
        Some(
            h_flex()
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(div().flex_1().text_sm().child(p.text.clone()))
                .when(can_apply, |row| {
                    row.child(
                        Button::new("import-apply")
                            .primary()
                            .small()
                            .label(t(LANG, "import.apply"))
                            .on_click(cx.listener(|this, _, window, cx| this.apply_import(window, cx))),
                    )
                })
                .child(Button::new("import-cancel").ghost().small().label(t(LANG, "import.cancel")).on_click(cx.listener(|this, _, _, cx| {
                    this.pending_import = None;
                    cx.notify();
                }))),
        )
    }

    /// Completa / Calma / Foco. The quiet theme follows unless the user picked one.
    pub(super) fn set_ui_mode(&mut self, mode: UiMode, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.ui_mode = mode;
        if mode == UiMode::Focus {
            self.left_open = false;
            self.show_focus_hint(cx);
        } else {
            self.left_open = true;
        }
        self.left_peek = false;
        theme::apply(&self.settings, Some(window), cx);
        let _ = self.settings.save(&settings_dir());
        cx.notify();
    }

    fn set_theme(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = Some(name.to_string());
        theme::apply(&self.settings, Some(window), cx);
        let _ = self.settings.save(&settings_dir());
    }

    // ---------- render ----------

    /// Copies the output into the Salida editor when it changed. While the user has text selected it
    /// waits (a new line would drop the selection); otherwise it follows the newest line.
    fn sync_output_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.output.lock().unwrap().lines().collect::<Vec<_>>().join("\n");
        if text == self.output_shown {
            return;
        }
        let selecting = !self.output_view.read(cx).selected_range().is_empty();
        if selecting {
            return;
        }
        let last = text.lines().count().saturating_sub(1) as u32;
        self.output_view.update(cx, |s, cx| {
            s.set_value(text.clone(), window, cx);
            s.set_cursor_position(Position { line: last, character: 0 }, window, cx);
        });
        self.output_link.clear(cx);
        self.output_link_at = None;
        self.output_shown = text;
    }

    /// The link under `pos` in the Salida: its byte range in the text and its URL.
    fn output_link_under(view: &Entity<EditorState>, pos: Point<Pixels>, cx: &App) -> Option<(std::ops::Range<usize>, String)> {
        let state = view.read(cx);
        let (offset, _) = state.index_for_mouse_position(pos);
        let text = state.text().to_string();
        let offset = offset.min(text.len());
        let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
        let line_end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
        let line = &text[line_start..line_end];
        let col = text[line_start..offset].chars().count();
        let (cols, url) = crate::model::links::link_at(line, col)?;
        let byte = |c: usize| line.char_indices().nth(c).map_or(line.len(), |(i, _)| i);
        Some((line_start + byte(cols.start)..line_start + byte(cols.end), url))
    }

    fn render_output(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.output_kind {
            OutputKind::Serial if self.output_child.is_some() => format!("{} · {} baud", t(LANG, "serial.title"), self.baud),
            _ => t(LANG, "output.title"),
        };
        let on_terminal = self.bottom == BottomTab::Terminal;
        let theme = cx.theme().clone();
        let tab = |id: &'static str, label: String, active: bool| underline_tab(id, label, active, &theme);
        let tab_n = |i: usize, active: bool| underline_tab(("term-tab", i), format!("{}", i + 1), active, &theme);
        let header = h_flex()
            .h(px(32.))
            .flex_none()
            .px_1()
            .gap_1()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.border)
            .child(tab("tab-output", title, self.bottom == BottomTab::Output).on_click(cx.listener(|this, _, _, cx| this.set_bottom(BottomTab::Output, cx))))
            .child(
                tab("tab-terminal", t(LANG, "terminal.title"), on_terminal)
                    .on_click(cx.listener(|this, _, window, cx| this.open_terminal(window, cx))),
            )
            .child(tab("tab-debug", format!("🐞 {}", t(LANG, "debug.title")), self.bottom == BottomTab::Debug).on_click(cx.listener(|this, _, _, cx| this.set_bottom(BottomTab::Debug, cx))))
            .when(on_terminal, |row| {
                row.children((0..self.terminals.len()).filter(|_| self.terminals.len() > 1).map(|i| {
                    tab_n(i, i == self.active_term)
                        .on_click(cx.listener(move |this, _, window, cx| this.switch_terminal(i, window, cx)))
                }))
                .child(
                    Button::new("term-new")
                        .ghost()
                        .xsmall()
                        .label("+")
                        .tooltip(t(LANG, "terminal.new"))
                        .on_click(cx.listener(|this, _, window, cx| this.new_terminal(window, cx))),
                )
                .child(
                    Button::new("term-close")
                        .ghost()
                        .xsmall()
                        .label("×")
                        .tooltip(t(LANG, "terminal.close"))
                        .on_click(cx.listener(|this, _, window, cx| this.close_terminal(window, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("max-output")
                    .ghost()
                    .xsmall()
                    .label(if self.bottom_max { "⤡" } else { "⤢" })
                    .tooltip(t(LANG, if self.bottom_max { "bottom.restore" } else { "bottom.maximize" }))
                    .on_click(cx.listener(|this, _, window, cx| this.on_toggle_bottom_max(&ToggleBottomMax, window, cx))),
            )
            .child(Button::new("hide-output").ghost().xsmall().label(t(LANG, "output.hide")).on_click(cx.listener(
                |this, _, _, cx| {
                    this.show_output = false;
                    this.bottom_max = false;
                    this.hide_terminals(cx);
                    cx.notify();
                },
            )));
        let body = if on_terminal {
            div().flex_1().min_h_0().child(self.terminals[self.active_term].clone()).into_any_element()
        } else if self.bottom == BottomTab::Debug {
            self.render_debug(cx)
        } else {
            self.sync_output_view(window, cx);
            let view = self.output_view.clone();
            div()
                .id("output-lines")
                .flex_1()
                .min_h_0()
                .px_2()
                // Ctrl+click on a link (the `http://localhost:3000` of `npm run dev`) opens it.
                .capture_any_mouse_down({
                    let view = view.clone();
                    cx.listener(move |_, ev: &MouseDownEvent, _, cx| {
                        if ev.button != MouseButton::Left || !ev.modifiers.control {
                            return;
                        }
                        if let Some((_, url)) = Self::output_link_under(&view, ev.position, cx) {
                            cx.open_url(&url);
                            cx.stop_propagation();
                        }
                    })
                })
                // Ctrl held over a link: underline it, so it is clear that Ctrl+click opens it.
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    let at = (ev.modifiers.control && ev.pressed_button.is_none())
                        .then(|| Self::output_link_under(&view, ev.position, cx))
                        .flatten()
                        .map(|(range, _)| range);
                    if at == this.output_link_at {
                        return;
                    }
                    let style = HighlightStyle {
                        color: Some(cx.theme().blue),
                        underline: Some(UnderlineStyle { thickness: px(1.), color: Some(cx.theme().blue), wavy: false }),
                        ..Default::default()
                    };
                    match &at {
                        Some(r) => this.output_link.set(vec![TextDecoration::new(r.clone(), style)], cx),
                        None => this.output_link.clear(cx),
                    }
                    this.output_link_at = at;
                }))
                .child(
                    Editor::new(&self.output_view)
                        .bordered(false)
                        .p_0()
                        .h(relative(1.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(cx.theme().mono_font_size),
                )
                .into_any_element()
        };
        v_flex().size_full().bg(theme.background).border_t_1().border_color(theme.border).child(header).child(body)
    }

    /// Which bottom-bar tools apply: the open .ino counts as a sketch even inside a bigger folder.
    fn bar(&self) -> BarLayout {
        let lang = self.tabs.active().and_then(|t| language_for(&t.path));
        let kind = if lang == Some(LanguageId::Arduino) { ProjectKind::Sketch } else { self.kind };
        let js_open = matches!(lang, Some(LanguageId::JavaScript | LanguageId::TypeScript));
        bar_layout(kind, js_open, self.scripts.clone())
    }

    /// The program ZeusCode is running (not the serial monitor).
    fn program_running(&self) -> bool {
        self.output_child.is_some() && self.output_kind == OutputKind::Process
    }

    /// The status bar; `minimal`: its items without the bar (for the top line of Calma/Foco): ▶
    /// as yellow text, errors only when there are some, no usage meter.
    fn render_status(&self, minimal: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.guard.is_busy();
        let bar = self.bar();
        let running = self.program_running();
        let url = if running { self.output.lock().unwrap().lines().filter_map(dev_url).last() } else { None };
        let view_script = cx.entity();
        let current_script = self.script.clone();
        let run_label = match (&bar.kind, &self.script) {
            (BarKind::Node, Some(s)) if !bar.scripts.is_empty() => format!("▶ {} · {s}", t(LANG, bar.run_key)),
            _ => format!("▶ {}", t(LANG, bar.run_key)),
        };
        let status_text = match &self.run_state {
            RunState::Idle => String::new(),
            RunState::Compiling => t(LANG, "run.compiling"),
            RunState::Uploading => t(LANG, "run.uploading"),
            RunState::Done(s) | RunState::Failed(s) => s.clone(),
        };
        let failed = matches!(self.run_state, RunState::Failed(_)) || !self.diagnostics.is_empty();
        let board_text = match &self.board_error {
            Some(e) => e.clone(),
            None => crate::bottom_bar_text(&self.port_choice(), LANG),
        };
        let ports = self.ports.clone();
        let view = cx.entity();
        let view_baud = cx.entity();
        let view_theme = cx.entity();
        let current_baud = self.baud;
        let current_mode = self.settings.ui_mode;
        let theme = cx.theme().clone();
        // "TS · 0 errores" for the open file, from the language server (red when there are errors).
        let lang_status = self.tabs.active().and_then(|tab| {
            let short = match language_for(&tab.path)? {
                LanguageId::TypeScript => "TS",
                LanguageId::JavaScript => "JS",
                LanguageId::Arduino => "Arduino",
            };
            let n = self.lsp.error_count(&tab.path);
            Some((format!("{short} · {}", tf(LANG, "status.errors", &[("n", &n.to_string())])), n > 0))
        });
        let run_disabled = busy || self.root.is_none();
        let lang_status = if minimal { lang_status.filter(|(_, errors)| *errors) } else { lang_status };

        h_flex()
            .w_full()
            .flex_none()
            .gap(px(18.))
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(!minimal, |row| {
                row.h(px(30.)).px_3().bg(theme.title_bar).border_t_1().border_color(theme.border).font_family(theme.mono_font_family.clone())
            })
            .when(minimal && bar.show_run && !running, |row| {
                row.child(
                    div()
                        .id("run")
                        .flex_none()
                        .text_color(theme.yellow)
                        .when(run_disabled, |d| d.opacity(0.45))
                        .when(!run_disabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.8)).on_click(cx.listener(|this, _, window, cx| this.run(window, cx))))
                        .child(run_label.clone()),
                )
            })
            .when(!minimal && bar.show_run && !running, |row| {
                // The page's green pill; its dark text is the page's fixed tint.
                row.child(
                    div()
                        .id("run")
                        .flex_none()
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(theme.green)
                        .text_color(rgb(0x06260f))
                        .font_family(theme.font_family.clone())
                        .font_weight(FontWeight::BOLD)
                        .when(run_disabled, |d| d.opacity(0.45))
                        .when(!run_disabled, |d| {
                            d.cursor_pointer().hover(|s| s.opacity(0.9)).on_click(cx.listener(|this, _, window, cx| this.run(window, cx)))
                        })
                        .child(run_label),
                )
            })
            .when(bar.scripts.len() > 1 && !running, |row| {
                let scripts = bar.scripts.clone();
                row.child(Button::new("script").ghost().small().label("▾").dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for name in scripts.iter() {
                        let view = view_script.clone();
                        let n = name.clone();
                        menu = menu.item(PopupMenuItem::new(format!("npm run {name}")).checked(current_script.as_ref() == Some(name)).on_click(
                            move |_, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.script = Some(n.clone());
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                }))
            })
            .when(running, |row| {
                row.child(
                    Button::new("stop-program")
                        .danger()
                        .xsmall()
                        .label(format!("■ {}", t(LANG, "usage.stop")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.stop_output();
                            cx.notify();
                        })),
                )
            })
            // 🗄️ an open .sql: try the migration on the local Supabase, or copy it for production.
            .when_some(self.tabs.active().map(|t| t.path.clone()).filter(|p| crate::model::sql_safe::is_sql(p)), |row, path| {
                let local = self.root.as_ref().is_some_and(|r| crate::model::sql_safe::is_migration(r, &path));
                row.when(local, |r| {
                    r.child(Button::new("sql-local").ghost().xsmall().label(t(LANG, "sql.local")).on_click(cx.listener(|this, _, _, cx| this.sql_apply_local(cx))))
                })
                .child(Button::new("sql-prod").ghost().xsmall().label(t(LANG, "sql.copy_prod")).on_click(cx.listener(|this, _, window, cx| this.sql_copy_prod(window, cx))))
            })
            // CI of the branch (GitHub Actions through gh).
            .when_some(self.ci, |row, ci| {
                use crate::model::pr::Ci;
                let (text, color) = match ci {
                    Ci::Passed => ("CI ✓", theme.green),
                    Ci::Failed => ("CI ✗", theme.red),
                    Ci::Running => ("CI ⏳", theme.yellow),
                };
                row.child(div().flex_none().text_color(color).child(text))
            })
            // 2-C: the open chat's AI mode.
            .when(self.assistant_open, |row| {
                let m = self.assistant.read(cx).active_mode();
                row.child(div().flex_none().text_color(theme.yellow).child(format!("{} {}", m.icon(), t(LANG, &format!("mode.{}", m.id())))))
            })
            // ⏳ the usage limit and when it resets; 🧠 how full the open chat's context is.
            .when_some(self.limit_reset.clone(), |row, at| row.child(div().flex_none().text_color(theme.warning).child(tf(LANG, "usage.limit", &[("at", &at)]))))
            .when_some(self.assistant.read(cx).active_context().filter(|_| self.assistant_open), |row, pct| {
                row.child(div().flex_none().text_color(if pct >= 80 { theme.warning } else { theme.muted_foreground }).child(tf(LANG, "usage.context", &[("pct", &pct.to_string())])))
            })
            // ⬆ a newer version: download its Setup and run it (it installs over this one).
            .when_some(self.update.clone(), |row, rel| {
                let (a, b, c) = rel.version;
                let label = if self.updating { t(LANG, "update.downloading") } else { tf(LANG, "update.available", &[("v", &format!("{a}.{b}.{c}"))]) };
                row.child(
                    div()
                        .id("status-update")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(theme.yellow)
                        .hover(|s| s.opacity(0.85))
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| this.show_update(rel.clone(), window, cx))),
                )
            })
            // 🔌 how many local servers are listening; a click opens the list.
            .when(!self.servers.is_empty(), |row| {
                row.child(
                    div()
                        .id("status-servers")
                        .flex_none()
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.foreground))
                        .child(tf(LANG, "servers.count", &[("n", &self.servers.len().to_string())]))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.left = LeftTab::Servers;
                            cx.notify();
                        })),
                )
            })
            // The project's branch, always next to ▶ (Juan's request); a click opens the Git panel.
            .when_some(self.git.read(cx).branch(), |row, branch| {
                row.child(
                    div()
                        .id("status-branch")
                        .flex_none()
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.foreground))
                        .child(format!("⎇ {branch}"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.left = LeftTab::Git;
                            this.git.update(cx, |g, cx| g.refresh(cx));
                            cx.notify();
                        })),
                )
            })
            .when_some(url, |row, url| {
                let open = url.clone();
                row.child(
                    div()
                        .id("dev-url")
                        .flex_none()
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.cyan))
                        .child(url.trim_start_matches("http://").to_string())
                        .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t(LANG, "run.open_browser")).build(window, cx))
                        .on_click(move |_, _, cx| cx.open_url(&open)),
                )
            })
            .when(bar.show_board, |row| row.child(Button::new("board").ghost().xsmall().label(board_text).dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for p in ports.iter() {
                    let address = p.address.clone();
                    let label = crate::bottom_bar_text(&PortChoice::One(p.clone()), LANG);
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            this.selected_port = Some(address.clone());
                            cx.notify();
                        });
                    }));
                }
                let refresh = view.clone();
                menu.separator().item(PopupMenuItem::new(t(LANG, "board.refresh")).on_click(move |_, _, cx| {
                    refresh.update(cx, |this, cx| this.refresh_ports(cx));
                }))
            })))
            .when(bar.show_serial, |row| {
                row.child(
                    Button::new("serial")
                        .ghost()
                        .xsmall()
                        .disabled(busy)
                        .label(t(LANG, "serial.title"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_serial(cx))),
                )
                .child(Button::new("baud").ghost().xsmall().label(format!("{current_baud}")).dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for b in BAUD_RATES {
                    let view = view_baud.clone();
                    menu = menu.item(PopupMenuItem::new(b.to_string()).checked(b == current_baud).on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            this.baud = b;
                            cx.notify();
                        });
                    }));
                }
                menu
            }))
            })
            // 2-D: explain the error (or the line) with the AI.
            .when(lang_status.as_ref().is_some_and(|(_, e)| *e) || !self.diagnostics.is_empty(), |row| {
                row.child(
                    div()
                        .id("status-explain")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(theme.yellow)
                        .hover(|s| s.opacity(0.85))
                        .child(t(LANG, "bug.explain"))
                        .on_click(cx.listener(|this, _, window, cx| this.explain_error(window, cx))),
                )
            })
            .when_some(lang_status, |row, (text, errors)| {
                row.child(
                    div()
                        .id("lang-status")
                        .flex_none()
                        .when(errors, |d| d.text_color(theme.danger).cursor_pointer())
                        .child(text)
                        .on_click(cx.listener(|this, _, window, cx| this.go_to_first_error(window, cx))),
                )
            })
            .child(
                div()
                    .id("run-status")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(if failed { theme.danger } else { theme.muted_foreground })
                    .child(status_text)
                    .on_click(cx.listener(|this, _, window, cx| this.go_to_first_error(window, cx))),
            )
            .when(!minimal, |row| row.child(self.render_usage(cx)))
            .child(
                div()
                    .id("ai-status")
                    .flex_none()
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .font_family(theme.font_family.clone())
                    .text_color(if self.assistant_open { theme.yellow } else { theme.muted_foreground })
                    .hover(|s| s.bg(theme.secondary).text_color(theme.foreground))
                    .child(t(LANG, "ai.status_button"))
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t(LANG, "ai.title")).build(window, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_assistant(window, cx))),
            )
            .child(Button::new("theme").ghost().xsmall().icon(IconName::Palette).dropdown_menu(move |menu, _, cx| {
                let mut menu = menu;
                for (label, appearance) in [
                    (t(LANG, "theme.system"), Appearance::System),
                    (t(LANG, "theme.light"), Appearance::Light),
                    (t(LANG, "theme.dark"), Appearance::Dark),
                ] {
                    let view = view_theme.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.set_appearance(appearance, window, cx));
                    }));
                }
                menu = menu.separator().label(t(LANG, "ui.mode"));
                for (id, mode) in [(CommandId::UiFull, UiMode::Full), (CommandId::UiCalm, UiMode::Calm), (CommandId::UiFocus, UiMode::Focus)] {
                    let view = view_theme.clone();
                    menu = menu.item(PopupMenuItem::new(t(LANG, command_spec(id).label_key)).checked(current_mode == mode).on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.set_ui_mode(mode, window, cx));
                    }));
                }
                menu = menu.separator();
                let sources = import_sources();
                if sources.is_empty() {
                    menu = menu.item(PopupMenuItem::new(t(LANG, "import.none")).disabled(true));
                }
                for src in sources {
                    let view = view_theme.clone();
                    let label = tf(LANG, "import.title", &[("editor", src.kind.label())]);
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let src = src.clone();
                        view.update(cx, |this, cx| this.prepare_import(src, cx));
                    }));
                }
                menu = menu.separator();
                for name in theme::names(cx) {
                    let view = view_theme.clone();
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.set_theme(name.clone(), window, cx));
                    }));
                }
                menu
            }))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        self.close_stale_big_diff(cx);
        self.sync_assistant(cx);
        let editor = Editor::new(&self.editor)
            .bordered(false)
            .p_0()
            .h(relative(1.))
            .font_family(cx.theme().mono_font_family.clone())
            .text_size(cx.theme().mono_font_size);

        let mode = self.settings.ui_mode;
        if mode == UiMode::Focus && self.focus_hint_until.is_none() {
            self.show_focus_hint(cx);
        }
        let minimal = mode != UiMode::Full;
        let focus = mode == UiMode::Focus;
        if self.assistant.read(cx).plain != minimal {
            self.assistant.update(cx, |a, _| a.plain = minimal);
        }
        // Foco: the code in a centered reading column (about 100 characters wide).
        let editor_box = if focus {
            let w = cx.theme().mono_font_size * 62.;
            h_flex().w_full().flex_1().min_h_0().justify_center().child(v_flex().h_full().w_full().max_w(w).relative().child(self.render_focus_line(cx)).child(div().flex_1().min_h_0().child(editor)).child(ctrl_wheel_zoom(cx.entity().downgrade()))).into_any_element()
        } else {
            v_flex().w_full().flex_1().relative().child(editor).child(ctrl_wheel_zoom(cx.entity().downgrade())).into_any_element()
        };
        let top = v_flex()
            .size_full()
            .when(mode == UiMode::Full, |v| v.child(self.render_tabs(cx)))
            .when(mode == UiMode::Calm, |v| v.child(self.render_tabs_plain(cx)))
            .child(match (&self.diff, &self.commit_view) {
                _ if self.new_project.is_some() => v_flex().w_full().flex_1().min_h_0().children(self.new_project.clone()),
                (None, None) if self.conflict_view.is_some() => v_flex().w_full().flex_1().min_h_0().children(self.conflict_view.clone()),
                _ if self.big_diff.is_some() => v_flex().w_full().flex_1().min_h_0().children(self.big_diff.clone()),
                _ if self.pr_view.is_some() => v_flex().w_full().flex_1().min_h_0().children(self.pr_view.clone()),
                _ if self.components.is_some() => v_flex().w_full().flex_1().min_h_0().children(self.components.clone()),
                _ if self.board_open => v_flex().w_full().flex_1().min_h_0().child(self.render_board(cx)),
                (Some(d), _) => v_flex().w_full().flex_1().min_h_0().child(d.clone()),
                (None, Some(c)) => v_flex().w_full().flex_1().min_h_0().child(c.clone()),
                (None, None) => v_flex().w_full().flex_1().min_h_0().child(editor_box),
            });
        // 🔀 A PR open: code | PR side by side, the divider drags.
        let top = match self.pr_side.clone() {
            Some(pr) => v_flex()
                .size_full()
                .child(
                    div().flex_1().min_h_0().w_full().child(
                        h_resizable("code-pr")
                            .child(resizable_panel().size_range(px(240.)..Pixels::MAX).child(top))
                            .child(resizable_panel().size(px(440.)).size_range(px(280.)..Pixels::MAX).child(pr)),
                    ),
                )
                .into_any_element(),
            None => top.into_any_element(),
        };
        // Editor above, output/terminal below; the divider drags and the editor keeps at least 120 px.
        let center = if self.show_output {
            let view = cx.entity().downgrade();
            v_resizable("center")
                .on_resize(move |state, _, cx| {
                    let (sizes, container) = {
                        let st = state.read(cx);
                        (st.sizes().clone(), st.container_size())
                    };
                    let _ = view.update(cx, |this, _| this.bottom_resized(&sizes, container));
                })
                .child(resizable_panel().size_range(px(120.)..Pixels::MAX).visible(!self.bottom_max).child(top))
                .child(
                    resizable_panel()
                        .size(px(self.settings.bottom_height.unwrap_or(240.).max(120.)))
                        .size_range(px(120.)..Pixels::MAX)
                        .child(self.render_output(window, cx)),
                )
                .into_any_element()
        } else {
            top.into_any_element()
        };

        v_flex()
            .id("workspace")
            .track_focus(&self.focus_handle)
            .size_full()
            .on_action(cx.listener(Self::on_open_folder))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_run))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_toggle_terminal))
            .on_action(cx.listener(Self::on_toggle_bottom_max))
            .on_action(cx.listener(Self::on_quit))
            .on_action(cx.listener(Self::on_find_in_project))
            .on_action(cx.listener(Self::on_open_palette))
            .on_action(cx.listener(Self::on_toggle_assistant))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_toggle_bottom_panel))
            .on_action(cx.listener(Self::on_toggle_breakpoint))
            .on_action(cx.listener(Self::on_debug_continue))
            .on_action(cx.listener(Self::on_debug_step_over))
            .on_action(cx.listener(Self::on_debug_step_into))
            .on_action(cx.listener(Self::on_debug_step_out))
            .on_action(cx.listener(Self::on_debug_stop))
            .when(!minimal, |v| v.child(self.render_menu_bar(cx)))
            .when(minimal, |v| v.child(self.render_topline(cx)))
            .child(if self.map_open {
                div().flex_1().min_h_0().w_full().relative().child(self.map.clone()).child(ctrl_wheel_zoom(cx.entity().downgrade())).into_any_element()
            } else {
                let view = cx.entity().downgrade();
                // Only the space left between the menu and the status bar: long output (npm run dev)
                // must scroll inside its panel, never push the status bar out of the window.
                h_flex().flex_1().min_h_0().w_full().overflow_hidden().relative().when(!minimal, |h| h.child(self.render_rail(cx))).when(focus && !self.left_open, |h| h.child(self.render_peek_edge(cx))).child(div().flex_1().min_w_0().h_full().child(h_resizable("main")
                    .on_resize(move |state, _, cx| {
                        let sizes = state.read(cx).sizes().clone();
                        let _ = view.update(cx, |this, _| this.assistant_resized(&sizes));
                    })
                    .child(resizable_panel().size(px(260.)).visible(self.left_open).child(self.render_left_box(cx)))
                    .child(resizable_panel().child(center))
                    .child(
                        resizable_panel()
                            .size(px(self.settings.assistant_width.unwrap_or(380.).clamp(300., 720.)))
                            .size_range(px(300.)..px(720.))
                            .visible(self.assistant_open)
                            .child(self.assistant.clone()),
                    )))
                    .into_any_element()
            })
            .children(self.render_import_bar(cx))
            .when(!minimal, |v| v.child(self.render_status(false, cx)))
            .children(self.render_focus_hint(cx))
            .children(self.palette.clone().map(|p| {
                // Over everything, top center; a click outside closes it.
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .pt(px(60.))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        this.palette = None;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(p))
            }))
    }
}

impl Drop for Workspace {
    /// Never leave arduino-cli holding the COM port, or a dev server running, after ZeusCode closes.
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// After a Vite + Tailwind project is created: the plugin in vite.config and the import in the CSS.
fn patch_vite_tailwind(dir: &Path) {
    for name in ["vite.config.ts", "vite.config.js"] {
        let f = dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&f) {
            let _ = std::fs::write(&f, vite_tailwind_patch(&text));
            break;
        }
    }
    let css = dir.join("src").join("index.css");
    let text = std::fs::read_to_string(&css).unwrap_or_default();
    let _ = std::fs::write(&css, css_tailwind_patch(&text));
}

/// Ctrl + mouse wheel over its parent zooms (the code or the Map). Listens in the capture phase so
/// the editor's own scrolling never sees that wheel; plain wheel scrolls as before.
fn ctrl_wheel_zoom(view: WeakEntity<Workspace>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let view = view.clone();
            let pinch_view = view.clone();
            window.on_mouse_event(move |ev: &ScrollEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture || !ev.modifiers.control || !bounds.contains(&ev.position) {
                    return;
                }
                let steps = match ev.delta {
                    ScrollDelta::Pixels(p) => wheel_pixel_steps(f32::from(p.y)),
                    ScrollDelta::Lines(l) => wheel_line_steps(l.y),
                };
                let _ = view.update(cx, |this, cx| this.zoom_by(steps, cx));
                cx.stop_propagation();
            });
            // Two fingers on the trackpad (pinch): the same zoom, a step every 10 %.
            window.on_mouse_event(move |ev: &PinchEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture || !bounds.contains(&ev.position) {
                    return;
                }
                let _ = pinch_view.update(cx, |this, cx| this.zoom_by(pinch_steps(ev.delta), cx));
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The side panel starts open except in Foco.
fn settings_focus_left(mode: &UiMode) -> bool {
    *mode != UiMode::Focus
}

/// `(0, 2, 3)` → `"0.2.3"`.
fn version_text((a, b, c): (u32, u32, u32)) -> String {
    format!("{a}.{b}.{c}")
}
