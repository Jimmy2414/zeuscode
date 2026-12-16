//! Live errors, completion and hover: the editor talks LSP to the servers zeus-lsp starts.
//! Reader threads only write into `Shared`; the UI polls it (no GPUI calls off the main thread).
//! Writes never block: each LspClient has its own writer thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use gpui_kit::component::input::{CompletionProvider, HoverProvider, Rope, RopeExt};
use gpui_kit::*;
use lsp_types::{CompletionContext, CompletionResponse, CompletionTextEdit, Hover};
use serde_json::{json, Value};

use zeus_board::ProjectPrefs;
use zeus_lsp::client::{LspClient, CLOSED};
use zeus_lsp::document::{
    char_col_to_utf16, filter_completions, lsp_language_id, parse_diagnostics, path_to_uri, uri_to_path,
    utf16_to_char_col, visible_span, with_word_edits, word_before, ChangeBatcher, DocTable, Sync,
};
use zeus_lsp::{
    language_for, spec_for, starts_lazily, LanguageId, LspManager, ProcessSpawner, SystemClock, ToolPaths, DEFAULT_IDLE,
};

const BATCH: Duration = Duration::from_millis(300);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Notifications kept while a server initializes; past this it is treated as failed.
const MAX_QUEUED: usize = 2000;

/// Paths compare case-insensitively on Windows; servers may encode the drive differently.
fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

#[derive(Default)]
struct Shared {
    diagnostics: HashMap<String, Vec<lsp_types::Diagnostic>>,
    generation: u64,
    /// Servers that closed by themselves or failed to initialize.
    closed: Vec<u32>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Pending = Arc<Mutex<Option<Vec<(&'static str, Value)>>>>;

struct Conn {
    client: Arc<LspClient>,
    ready: Arc<AtomicBool>,
    /// Notifications waiting for `initialize`; `None` once they went out. After that everything goes
    /// straight into the client's single ordered queue, so a request never overtakes a didChange.
    pending: Pending,
}

/// The tab the editor shows, whether or not a server is attached yet.
struct Wanted {
    path: PathBuf,
    root: PathBuf,
    lang: LanguageId,
    language_id: &'static str,
}

struct Active {
    uri: String,
    pid: u32,
}

/// State of live errors for JS/TS, shown in the usage panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsLive {
    On,
    Off,
    PausedForDevServer,
}

/// Live errors for JS/TS: off when the user turned them off; paused while a dev server runs,
/// unless the user pressed Reanudar during this run (`resumed`).
pub fn ts_live_state(off: bool, dev_running: bool, resumed: bool) -> TsLive {
    if off {
        TsLive::Off
    } else if dev_running && !resumed {
        TsLive::PausedForDevServer
    } else {
        TsLive::On
    }
}

struct Hub {
    manager: LspManager<SystemClock, ProcessSpawner>,
    tools: ToolPaths,
    conns: HashMap<u32, Conn>,
    docs: DocTable,
    wanted: Option<Wanted>,
    active: Option<Active>,
    batcher: ChangeBatcher,
    shared: Arc<Mutex<Shared>>,
    seen_generation: u64,
    missing_reported: bool,
    board: Arc<Mutex<Option<String>>>,
    ts_off: bool,
    dev_running: bool,
    /// Reanudar was pressed while the dev server runs: live errors stay on until it stops.
    dev_resumed: bool,
}

/// Cheap to clone; lives on the UI thread.
#[derive(Clone)]
pub struct LspBridge(Rc<RefCell<Hub>>);

/// Folder a server runs in: the sketch folder for Arduino files, else the opened folder.
fn project_dir(path: &Path, root: &Path, lang: LanguageId) -> PathBuf {
    match (lang, path.parent()) {
        (LanguageId::Arduino, Some(dir)) if zeus_board::check_sketch_layout(dir).is_ok() => dir.to_path_buf(),
        _ => root.to_path_buf(),
    }
}

fn initialize_params(dir: &Path) -> Value {
    let uri = path_to_uri(dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    json!({
        "processId": std::process::id(),
        "rootUri": uri,
        "workspaceFolders": [{"uri": uri, "name": name}],
        "capabilities": {
            "general": {"positionEncodings": ["utf-16"]},
            "textDocument": {
                "synchronization": {"didSave": true},
                "publishDiagnostics": {"relatedInformation": false},
                "completion": {"completionItem": {"snippetSupport": false, "documentationFormat": ["plaintext", "markdown"]}},
                "hover": {"contentFormat": ["plaintext", "markdown"]}
            }
        },
        "initializationOptions": {}
    })
}

impl LspBridge {
    pub fn new(tools: ToolPaths) -> Self {
        let resolve_tools = tools.clone();
        let board: Arc<Mutex<Option<String>>> = Arc::default();
        let resolve_board = board.clone();
        let manager = LspManager::new(SystemClock, ProcessSpawner::default(), DEFAULT_IDLE, move |lang, dir| {
            // The board this sketch last compiled for, else the connected board's default (e.g. a Pico).
            let fqbn = ProjectPrefs::load(dir).fqbn.or_else(|| lock(&resolve_board).clone());
            spec_for(lang, dir, fqbn.as_deref(), &resolve_tools)
        });
        LspBridge(Rc::new(RefCell::new(Hub {
            manager,
            tools,
            conns: HashMap::new(),
            docs: DocTable::default(),
            wanted: None,
            active: None,
            batcher: ChangeBatcher::new(BATCH),
            shared: Arc::default(),
            seen_generation: 0,
            missing_reported: false,
            board,
            ts_off: false,
            dev_running: false,
            dev_resumed: false,
        })))
    }

    /// The editor now shows `path` with `text`. Returns the name of a missing tool (once) if live errors can't run.
    /// JS/TS servers start on the first keystroke instead (see `sync`).
    pub fn activate(&self, path: &Path, text: &str, root: &Path) -> Option<String> {
        let mut hub = self.0.borrow_mut();
        hub.active = None;
        hub.wanted = None;
        let (Some(lang), Some(language_id)) = (language_for(path), lsp_language_id(path)) else { return None };
        let dir = project_dir(path, root, lang);
        if spec_for(lang, &dir, None, &hub.tools).is_none() {
            if hub.missing_reported {
                return None;
            }
            hub.missing_reported = true;
            return Some(match lang {
                LanguageId::Arduino if hub.tools.arduino_language_server.is_none() => "arduino-language-server".into(),
                LanguageId::Arduino => "clangd".into(),
                _ => "typescript-language-server".into(),
            });
        }
        hub.wanted = Some(Wanted { path: path.to_path_buf(), root: root.to_path_buf(), lang, language_id });
        let already_running = hub.manager.running().iter().any(|l| starts_lazily(*l) == starts_lazily(lang));
        if hub.allowed(lang) && (!starts_lazily(lang) || already_running) {
            hub.attach(text);
        }
        None
    }

    /// A keystroke in the editor (the change goes out after a 300 ms pause, or before a completion).
    pub fn edited(&self) {
        let mut hub = self.0.borrow_mut();
        if let Some(lang) = hub.wanted.as_ref().map(|w| w.lang) {
            hub.batcher.edited(Instant::now());
            hub.manager.touch(lang);
        }
    }

    pub fn change_due(&self) -> bool {
        self.0.borrow_mut().batcher.due(Instant::now())
    }

    /// Brings the server up to `text`: a minimal change, or starts the server if the tab has none yet
    /// (first keystroke in JS/TS, or after an idle stop or a crash).
    pub fn sync(&self, text: &str) {
        let mut hub = self.0.borrow_mut();
        if hub.active.is_none() {
            let Some(lang) = hub.wanted.as_ref().map(|w| w.lang) else { return };
            if hub.allowed(lang) {
                hub.attach(text);
            }
            return;
        }
        hub.send_text(text);
    }

    /// Before save, compile or completion: the server must see what is on screen. Cheap when nothing changed.
    pub fn flush(&self, text: &str) {
        let mut hub = self.0.borrow_mut();
        hub.batcher.flush_now();
        if hub.active.is_some() {
            hub.send_text(text);
        }
    }

    pub fn did_save(&self, path: &Path) {
        let hub = self.0.borrow();
        let uri = path_to_uri(path);
        if let Some(pid) = hub.active.as_ref().filter(|a| a.uri == uri).map(|a| a.pid) {
            hub.send(pid, "textDocument/didSave", json!({"textDocument": {"uri": uri}}));
        }
    }

    /// A tab closed: the server forgets the document (a reopened file then gets a fresh didOpen).
    pub fn closed_tab(&self, path: &Path) {
        let mut hub = self.0.borrow_mut();
        let uri = path_to_uri(path);
        if let Some(pid) = hub.docs.close(&uri) {
            hub.send(pid, "textDocument/didClose", json!({"textDocument": {"uri": uri}}));
        }
        if hub.active.as_ref().is_some_and(|a| a.uri == uri) {
            hub.active = None;
        }
        let k = key(path);
        let mut shared = lock(&hub.shared);
        if shared.diagnostics.remove(&k).is_some() {
            shared.generation += 1;
        }
    }

    /// The connected board's default FQBN, used when a sketch has none saved yet.
    pub fn set_board(&self, fqbn: Option<String>) {
        let mut hub = self.0.borrow_mut();
        let changed = {
            let mut b = lock(&hub.board);
            let changed = *b != fqbn;
            *b = fqbn;
            changed
        };
        // Re-attach on the next sync so the manager swaps the sketch server for the new board.
        if changed && hub.wanted.as_ref().is_some_and(|w| w.lang == LanguageId::Arduino) {
            hub.active = None;
        }
    }

    /// The switch in the usage panel.
    pub fn set_ts_off(&self, off: bool) {
        let mut hub = self.0.borrow_mut();
        hub.ts_off = off;
        hub.stop_blocked();
    }

    /// A Next/Vite dev server is running: JS/TS live errors pause to leave it the RAM.
    pub fn set_dev_running(&self, running: bool) {
        let mut hub = self.0.borrow_mut();
        if hub.dev_running != running {
            hub.dev_running = running;
            // Each new run pauses again; Reanudar only lasts while this dev server runs.
            hub.dev_resumed = false;
            hub.stop_blocked();
        }
    }

    /// Reanudar in the usage panel: live errors run even while the dev server is up.
    pub fn resume_during_dev(&self) {
        self.0.borrow_mut().dev_resumed = true;
    }

    pub fn ts_live(&self) -> TsLive {
        let hub = self.0.borrow();
        ts_live_state(hub.ts_off, hub.dev_running, hub.dev_resumed)
    }

    /// True when new diagnostics arrived since the last call.
    pub fn take_diagnostics_update(&self) -> bool {
        let mut hub = self.0.borrow_mut();
        let generation = lock(&hub.shared).generation;
        let changed = generation != hub.seen_generation;
        hub.seen_generation = generation;
        changed
    }

    /// How many live errors the language server reports for `path` (for the status bar).
    pub fn error_count(&self, path: &Path) -> usize {
        let hub = self.0.borrow();
        let shared = lock(&hub.shared);
        shared.diagnostics.get(&key(path)).map_or(0, |list| {
            list.iter().filter(|d| d.severity.unwrap_or(lsp_types::DiagnosticSeverity::ERROR) == lsp_types::DiagnosticSeverity::ERROR).count()
        })
    }

    /// Live diagnostics for `path`, in editor char columns.
    pub fn diagnostics_for(&self, path: &Path, rope: &Rope) -> Vec<LiveMark> {
        let hub = self.0.borrow();
        let shared = lock(&hub.shared);
        let Some(list) = shared.diagnostics.get(&key(path)) else { return Vec::new() };
        let lines = rope.lines_len() as u32;
        list.iter()
            .filter(|d| d.range.start.line < lines.max(1))
            .map(|d| {
                let to_char = |p: lsp_types::Position| {
                    let line = if p.line < lines { rope.slice_line(p.line as usize).to_string() } else { String::new() };
                    (p.line, utf16_to_char_col(&line, p.character))
                };
                let (l0, mut c0) = to_char(d.range.start);
                let (l1, mut c1) = to_char(d.range.end);
                if l1 == l0 {
                    let line_chars = if l0 < lines {
                        rope.slice_line(l0 as usize).to_string().trim_end_matches(['\r', '\n']).chars().count() as u32
                    } else {
                        0
                    };
                    (c0, c1) = visible_span(line_chars, c0, c1);
                }
                LiveMark {
                    line0: l0,
                    col0: c0,
                    end_line0: l1,
                    end_col0: c1,
                    severity: d.severity.unwrap_or(lsp_types::DiagnosticSeverity::ERROR),
                    message: d.message.clone(),
                }
            })
            .collect()
    }

    /// True (once) when a server closed by itself or failed to start; the next keystroke restarts it.
    pub fn take_closed(&self) -> bool {
        let mut hub = self.0.borrow_mut();
        let closed: Vec<u32> = std::mem::take(&mut lock(&hub.shared).closed);
        let mut any = false;
        for pid in closed {
            if hub.conns.contains_key(&pid) {
                any = true;
                hub.forget(pid);
            }
        }
        any
    }

    /// Stops idle servers (10 min without use).
    pub fn tick_idle(&self) {
        let mut hub = self.0.borrow_mut();
        hub.manager.tick();
        let alive: Vec<u32> = hub.manager.ids().into_iter().map(|(id, _)| id).collect();
        let gone: Vec<u32> = hub.conns.keys().copied().filter(|id| !alive.contains(id)).collect();
        for pid in gone {
            hub.forget(pid);
        }
    }

    /// Detener in the usage panel. Only acts on servers this bridge started.
    pub fn stop_server(&self, pid: u32) {
        let mut hub = self.0.borrow_mut();
        if hub.conns.contains_key(&pid) {
            hub.forget(pid);
        }
    }

    /// Server processes, for the usage monitor.
    pub fn servers(&self) -> Vec<(u32, LanguageId)> {
        self.0.borrow().manager.ids()
    }

    /// Polite shutdown (at most ~1 s for all servers together), then kill the trees.
    pub fn stop_all(&self) {
        let mut hub = self.0.borrow_mut();
        let waits: Vec<_> = hub
            .conns
            .values()
            .filter(|c| c.ready.load(Ordering::SeqCst))
            .map(|c| (c.client.clone(), c.client.request("shutdown", Value::Null)))
            .collect();
        let deadline = Instant::now() + Duration::from_secs(1);
        for (client, rx) in waits {
            let _ = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
            let _ = client.notify("exit", Value::Null);
        }
        hub.conns.clear();
        hub.active = None;
        hub.wanted = None;
        hub.docs.clear();
        hub.manager.stop_all();
    }

    /// Client, document URI and UTF-16 position for a request at `offset`, if the server is ready.
    fn target(&self, rope: &Rope, offset: usize) -> Option<Target> {
        let mut hub = self.0.borrow_mut();
        if let Some(lang) = hub.wanted.as_ref().map(|w| w.lang) {
            hub.manager.touch(lang);
        }
        let active = hub.active.as_ref()?;
        let conn = hub.conns.get(&active.pid)?;
        if !conn.ready.load(Ordering::SeqCst) {
            return None;
        }
        let pos = rope.offset_to_position(offset);
        let line = rope.slice_line(pos.line as usize).to_string();
        let prev = pos.character.checked_sub(1).and_then(|c| line.chars().nth(c as usize));
        let character = char_col_to_utf16(&line, pos.character);
        let to_cursor: String = line.chars().take(pos.character as usize).collect();
        let word = word_before(&to_cursor).to_string();
        Some((conn.client.clone(), active.uri.clone(), lsp_types::Position::new(pos.line, character), prev, word))
    }
}

/// Client, document URI, UTF-16 position, char before the cursor, word being typed.
type Target = (Arc<LspClient>, String, lsp_types::Position, Option<char>, String);

pub struct LiveMark {
    pub line0: u32,
    pub col0: u32,
    pub end_line0: u32,
    pub end_col0: u32,
    pub severity: lsp_types::DiagnosticSeverity,
    pub message: String,
}

impl Hub {
    fn allowed(&self, lang: LanguageId) -> bool {
        !starts_lazily(lang) || ts_live_state(self.ts_off, self.dev_running, self.dev_resumed) == TsLive::On
    }

    /// Starts (or reuses) the wanted tab's server and brings it up to `text`.
    fn attach(&mut self, text: &str) {
        let Some((path, root, lang)) = self.wanted.as_ref().map(|w| (w.path.clone(), w.root.clone(), w.lang)) else {
            return;
        };
        let dir = project_dir(&path, &root, lang);
        let before: Vec<u32> = self.manager.ids().into_iter().map(|(id, _)| id).collect();
        let Some(pid) = self.manager.on_file_opened(&path, &dir) else { return };
        // The manager may have replaced a server (board change): forget the ones it stopped.
        let now: Vec<u32> = self.manager.ids().into_iter().map(|(id, _)| id).collect();
        for gone in before.into_iter().filter(|id| !now.contains(id)) {
            self.forget(gone);
        }
        if pid == 0 {
            return;
        }
        if !self.conns.contains_key(&pid) {
            let Some(conn) = self.connect(pid, &dir) else { return };
            self.conns.insert(pid, conn);
        }
        self.active = Some(Active { uri: path_to_uri(&path), pid });
        self.send_text(text);
    }

    /// didOpen or a minimal didChange for the active document.
    fn send_text(&mut self, text: &str) {
        let Some((uri, pid)) = self.active.as_ref().map(|a| (a.uri.clone(), a.pid)) else { return };
        let language_id = self.wanted.as_ref().map_or("plaintext", |w| w.language_id);
        match self.docs.sync(&uri, pid, text) {
            Sync::Open { version } => self.send(pid, "textDocument/didOpen", json!({
                "textDocument": {"uri": uri, "languageId": language_id, "version": version, "text": text}
            })),
            Sync::Change { version, change } => self.send(pid, "textDocument/didChange", json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [change]
            })),
            Sync::Same => {}
        }
    }

    /// Stops JS/TS servers when they are switched off or paused; the next allowed keystroke restarts them.
    fn stop_blocked(&mut self) {
        if ts_live_state(self.ts_off, self.dev_running, self.dev_resumed) != TsLive::On {
            let lazy: Vec<u32> = self.manager.ids().into_iter().filter(|(_, l)| starts_lazily(*l)).map(|(id, _)| id).collect();
            for pid in lazy {
                self.forget(pid);
            }
        }
    }

    fn connect(&mut self, pid: u32, dir: &Path) -> Option<Conn> {
        let child = self.manager.spawner_mut().children.get_mut(&pid)?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let shared = self.shared.clone();
        let client = Arc::new(LspClient::start(stdout, stdin, move |method, params| {
            let mut s = lock(&shared);
            if method == "textDocument/publishDiagnostics" {
                let Some(path) = params.get("uri").and_then(Value::as_str).and_then(uri_to_path) else { return };
                let list = parse_diagnostics(&params);
                s.diagnostics.insert(key(&path), list);
                s.generation += 1;
            } else if method == CLOSED {
                s.closed.push(pid);
            }
        }));
        let ready = Arc::new(AtomicBool::new(false));
        let pending: Pending = Arc::new(Mutex::new(Some(Vec::new())));
        let (c, r, q, params, shared) =
            (client.clone(), ready.clone(), pending.clone(), initialize_params(dir), self.shared.clone());
        // initialize can take long (arduino-language-server prepares the sketch); notifications queue meanwhile.
        std::thread::spawn(move || {
            if c.request_blocking("initialize", params, Duration::from_secs(120)).is_err() {
                // Shown once like a crash; the bridge stops it and the next keystroke retries.
                lock(&shared).closed.push(pid);
                return;
            }
            let _ = c.notify("initialized", json!({}));
            let mut q = lock(&q);
            for (method, params) in q.take().unwrap_or_default() {
                let _ = c.notify(method, params);
            }
            r.store(true, Ordering::SeqCst);
        });
        Some(Conn { client, ready, pending })
    }

    fn send(&self, pid: u32, method: &'static str, params: Value) {
        let Some(conn) = self.conns.get(&pid) else { return };
        let mut q = lock(&conn.pending);
        match q.as_mut() {
            Some(waiting) if waiting.len() < MAX_QUEUED => waiting.push((method, params)),
            Some(_) => lock(&self.shared).closed.push(pid),
            None => {
                let _ = conn.client.notify(method, params);
            }
        }
    }

    /// Stops one server and drops everything that belonged to it (documents, squiggles).
    fn forget(&mut self, pid: u32) {
        if self.conns.remove(&pid).is_some() {
            self.manager.stop(pid);
        }
        let uris = self.docs.forget(pid);
        if !uris.is_empty() {
            let mut shared = lock(&self.shared);
            for uri in &uris {
                if let Some(path) = uri_to_path(uri) {
                    shared.diagnostics.remove(&key(&path));
                }
            }
            shared.generation += 1;
        }
        if self.active.as_ref().is_some_and(|a| a.pid == pid) {
            // `wanted` stays: the next keystroke starts a fresh server for this tab.
            self.active = None;
        }
    }
}

/// Converts a server-side UTF-16 position to the editor's character column.
fn to_editor_pos(rope: &Rope, p: lsp_types::Position) -> lsp_types::Position {
    if (p.line as usize) >= rope.lines_len() {
        return p;
    }
    let line = rope.slice_line(p.line as usize).to_string();
    lsp_types::Position::new(p.line, utf16_to_char_col(&line, p.character))
}

fn fix_completion_edits(resp: &mut CompletionResponse, rope: &Rope) {
    let items = match resp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => &mut list.items,
    };
    for item in items.iter_mut() {
        match item.text_edit.as_mut() {
            Some(CompletionTextEdit::Edit(e)) => {
                e.range.start = to_editor_pos(rope, e.range.start);
                e.range.end = to_editor_pos(rope, e.range.end);
            }
            Some(CompletionTextEdit::InsertAndReplace(e)) => {
                e.insert.start = to_editor_pos(rope, e.insert.start);
                e.insert.end = to_editor_pos(rope, e.insert.end);
                e.replace.start = to_editor_pos(rope, e.replace.start);
                e.replace.end = to_editor_pos(rope, e.replace.end);
            }
            None => {}
        }
    }
}

pub struct LspCompletion(pub LspBridge);

impl CompletionProvider for LspCompletion {
    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        // The server must see what is on screen before answering.
        self.0.flush(&rope.to_string());
        let Some((client, uri, position, prev, word)) = self.0.target(rope, offset) else {
            return Task::ready(Ok(CompletionResponse::Array(vec![])));
        };
        let context = match prev {
            Some(c @ ('.' | '>' | ':')) => json!({"triggerKind": 2, "triggerCharacter": c.to_string()}),
            _ => json!({"triggerKind": 1}),
        };
        let rx = client.request("textDocument/completion", json!({
            "textDocument": {"uri": uri}, "position": position, "context": context
        }));
        let rope = rope.clone();
        let cursor = rope.offset_to_position(offset);
        cx.background_spawn(async move {
            let value = rx.recv_timeout(REQUEST_TIMEOUT).map_err(|_| anyhow!("completion timeout"))?.map_err(|e| anyhow!(e))?;
            if value.is_null() {
                return Ok(CompletionResponse::Array(vec![]));
            }
            let resp: CompletionResponse = serde_json::from_value(value)?;
            let items = match resp {
                CompletionResponse::Array(items) => items,
                CompletionResponse::List(list) => list.items,
            };
            let mut items = filter_completions(items, &word);
            items.truncate(100);
            let mut resp = CompletionResponse::Array(items);
            fix_completion_edits(&mut resp, &rope);
            let CompletionResponse::Array(items) = resp else { unreachable!() };
            let start = cursor.character - word.chars().count() as u32;
            Ok(CompletionResponse::Array(with_word_edits(items, cursor.line, start, cursor.character)))
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text.chars().last().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '>' | ':'))
    }
}

pub struct LspHover(pub LspBridge);

impl HoverProvider for LspHover {
    fn hover(&self, rope: &Rope, offset: usize, _window: &mut Window, cx: &mut App) -> Task<Result<Option<Hover>>> {
        let Some((client, uri, position, _, _)) = self.0.target(rope, offset) else { return Task::ready(Ok(None)) };
        let rx = client.request("textDocument/hover", json!({"textDocument": {"uri": uri}, "position": position}));
        cx.background_spawn(async move {
            let value = rx.recv_timeout(REQUEST_TIMEOUT).map_err(|_| anyhow!("hover timeout"))?.map_err(|e| anyhow!(e))?;
            if value.is_null() {
                return Ok(None);
            }
            let mut hover: Hover = serde_json::from_value(value)?;
            // The editor places the popup itself; a UTF-16 range could point to the wrong characters.
            hover.range = None;
            Ok(Some(hover))
        })
    }
}

