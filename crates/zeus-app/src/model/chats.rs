//! The per-project chat index: which chats exist, their titles and Claude Code session ids.
//! It never holds conversation text: Claude Code keeps that, and `session/load` replays it.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

pub const INDEX_VERSION: u32 = 1;
const TITLE_MAX: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentKind {
    Claude,
    Codex,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMeta {
    pub id: String,
    /// The agent's session id, once the first session started.
    pub session_id: Option<String>,
    pub agent: AgentKind,
    /// Empty until the first message (the list shows "Chat nuevo").
    pub title: String,
    /// The user renamed it: the first message does not set the title.
    #[serde(default)]
    pub renamed: bool,
    /// The Claude Code copy (worktree) the chat works in, relative to the project:
    /// `.claude\worktrees\<name>`. `None` when it works on the project itself.
    #[serde(default)]
    pub worktree: Option<String>,
    /// 2-C: the AI mode of this chat ("pistas", "guiado", "directo"); `None` = Directo.
    #[serde(default)]
    pub mode: Option<String>,
    pub created: u64,
    pub updated: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatIndex {
    pub version: u32,
    pub project: String,
    pub last_open: Option<String>,
    /// Newest first.
    pub chats: Vec<ChatMeta>,
}

/// FNV-1a 64: stable across runs and Rust versions (std's hasher is not).
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The project path as a key: lowercased, `\` separators, no trailing separator.
fn project_key(project: &Path) -> String {
    let s = project.to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_end_matches('\\').to_string()
}

/// `<dir>\chats\<hash>.json`: one index per project folder.
pub fn index_path(dir: &Path, project: &Path) -> PathBuf {
    dir.join("chats").join(format!("{:016x}.json", fnv(&project_key(project))))
}

/// The chat title from its first message: first non-empty line, trimmed, at most 40 characters
/// ("…" when cut). Empty → empty (the UI shows "Chat nuevo").
pub fn title_from(first_message: &str) -> String {
    let line = first_message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() <= TITLE_MAX {
        return line.to_string();
    }
    let cut: String = line.chars().take(TITLE_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A new random-enough id: time, process and a counter, as 32 hex digits.
fn new_id(now: u64) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(now);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let mix = fnv(&format!("{nanos}-{}-{n}", std::process::id()));
    format!("{nanos:016x}{mix:016x}")
}

impl ChatIndex {
    fn empty(project: &Path) -> ChatIndex {
        ChatIndex { version: INDEX_VERSION, project: project.to_string_lossy().into_owned(), last_open: None, chats: Vec::new() }
    }

    /// Missing → empty. Broken → renamed to `.bak`, empty.
    pub fn load(dir: &Path, project: &Path) -> ChatIndex {
        let path = index_path(dir, project);
        let Ok(text) = std::fs::read_to_string(&path) else { return ChatIndex::empty(project) };
        match serde_json::from_str::<ChatIndex>(&text) {
            Ok(i) => i,
            Err(_) => {
                let mut bak = path.clone().into_os_string();
                bak.push(".bak");
                let _ = std::fs::rename(&path, PathBuf::from(bak));
                ChatIndex::empty(project)
            }
        }
    }

    /// Written to a temp file, then renamed over the old one.
    pub fn save(&self, dir: &Path, project: &Path) -> std::io::Result<()> {
        let path = index_path(dir, project);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)
    }

    pub fn get(&self, id: &str) -> Option<&ChatMeta> {
        self.chats.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ChatMeta> {
        self.chats.iter_mut().find(|c| c.id == id)
    }

    /// A new empty chat, first in the list. Returns its id.
    pub fn create(&mut self, agent: AgentKind, now: u64) -> String {
        let id = new_id(now);
        self.chats.insert(
            0,
            ChatMeta { id: id.clone(), session_id: None, agent, title: String::new(), renamed: false, worktree: None, mode: None, created: now, updated: now },
        );
        id
    }

    /// Stores the agent's session id, but only once a message was sent: Claude Code writes a
    /// conversation to disk with its first message, so an empty chat's id cannot be loaded later
    /// ("Resource not found"). `true` when the index changed (save it).
    pub fn record_session(&mut self, id: &str, sid: &str, sent: bool) -> bool {
        match self.get_mut(id) {
            Some(c) if sent && c.session_id.as_deref() != Some(sid) => {
                c.session_id = Some(sid.to_string());
                true
            }
            _ => false,
        }
    }

    pub fn rename(&mut self, id: &str, title: &str) {
        if let Some(c) = self.get_mut(id) {
            c.title = title.trim().to_string();
            c.renamed = true;
        }
    }

    /// The first message names the chat, unless it already has a title.
    pub fn title_if_new(&mut self, id: &str, first_message: &str) {
        if let Some(c) = self.get_mut(id) {
            if !c.renamed && c.title.is_empty() {
                c.title = title_from(first_message);
            }
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.chats.retain(|c| c.id != id);
        if self.last_open.as_deref() == Some(id) {
            self.last_open = None;
        }
    }

    /// `updated = now`, and it moves to the top.
    pub fn touch(&mut self, id: &str, now: u64) {
        if let Some(i) = self.chats.iter().position(|c| c.id == id) {
            let mut c = self.chats.remove(i);
            c.updated = now;
            self.chats.insert(0, c);
        }
    }
}

/// Where Claude Code keeps its copies, under the project.
const WORKTREES: [&str; 2] = [".claude", "worktrees"];

fn parts(p: &Path) -> Vec<String> {
    p.to_string_lossy().replace('/', "\\").split('\\').filter(|c| !c.is_empty()).map(str::to_string).collect()
}

/// `.claude\worktrees\<name>` when `path` is inside one of the project's Claude Code copies.
/// Case and slash style do not matter (Windows paths).
pub fn worktree_of(root: &Path, path: &Path) -> Option<String> {
    let (r, p) = (parts(root), parts(path));
    let n = r.len();
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if p.len() < n + 3 || !r.iter().zip(&p).all(|(a, b)| same(a, b)) {
        return None;
    }
    if !same(&p[n], WORKTREES[0]) || !same(&p[n + 1], WORKTREES[1]) {
        return None;
    }
    Some(format!("{}\\{}\\{}", WORKTREES[0], WORKTREES[1], p[n + 2]))
}

/// Forgets the copy of every chat whose folder is not among `existing` (`git worktree list`).
pub fn prune_missing(index: &mut ChatIndex, root: &Path, existing: &[PathBuf]) {
    let live: Vec<String> = existing.iter().filter_map(|p| worktree_of(root, p)).map(|w| w.to_lowercase()).collect();
    for c in &mut index.chats {
        if c.worktree.as_ref().is_some_and(|w| !live.contains(&w.to_lowercase())) {
            c.worktree = None;
        }
    }
}
