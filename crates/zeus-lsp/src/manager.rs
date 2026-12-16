use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::{language_for, LanguageId, ServerSpec};

type Resolver = Box<dyn Fn(LanguageId, &Path) -> Option<ServerSpec>>;

/// Servers idle this long are stopped (10 minutes).
pub const DEFAULT_IDLE: Duration = Duration::from_secs(600);

pub trait Clock {
    fn now(&self) -> Instant;
}

pub trait Spawner {
    fn spawn(&mut self, spec: &ServerSpec) -> u32;
    fn kill(&mut self, id: u32);
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

struct Running {
    spec: ServerSpec,
    id: u32,
    last_used: Instant,
    langs: Vec<LanguageId>,
}

fn same_server(a: LanguageId, b: LanguageId) -> bool {
    let shared = |l| matches!(l, LanguageId::JavaScript | LanguageId::TypeScript);
    a == b || (shared(a) && shared(b))
}

pub struct LspManager<C: Clock, S: Spawner> {
    clock: C,
    spawner: S,
    idle: Duration,
    servers: Vec<Running>,
    resolve: Resolver,
}

impl<C: Clock, S: Spawner> LspManager<C, S> {
    /// `resolve` says which server runs a language in a project (None = not installed).
    pub fn new(clock: C, spawner: S, idle: Duration, resolve: impl Fn(LanguageId, &Path) -> Option<ServerSpec> + 'static) -> Self {
        Self { clock, spawner, idle, servers: Vec::new(), resolve: Box::new(resolve) }
    }

    pub fn spawner_mut(&mut self) -> &mut S {
        &mut self.spawner
    }

    /// Stops every server (when ZeusCode closes).
    pub fn stop_all(&mut self) {
        for s in self.servers.drain(..) {
            self.spawner.kill(s.id);
        }
    }

    /// Starts (or reuses) the server for this file's language. Returns its process id.
    pub fn on_file_opened(&mut self, path: &Path, project_dir: &Path) -> Option<u32> {
        let lang = language_for(path)?;
        let spec = (self.resolve)(lang, project_dir)?;
        let now = self.clock.now();
        if let Some(s) = self.servers.iter_mut().find(|s| s.spec == spec) {
            s.last_used = now;
            if !s.langs.contains(&lang) {
                s.langs.push(lang);
            }
            return Some(s.id);
        }
        // Same project and language family but a different command (the board changed):
        // the old server answers for the wrong board, so it stops.
        let replaced: Vec<u32> = self
            .servers
            .iter()
            .filter(|s| s.spec.cwd == spec.cwd && s.langs.iter().any(|l| same_server(*l, lang)))
            .map(|s| s.id)
            .collect();
        for id in replaced {
            self.stop(id);
        }
        let id = self.spawner.spawn(&spec);
        if id == 0 {
            // Spawn failed: nothing registered, so the next open tries again.
            return Some(0);
        }
        self.servers.push(Running { spec, id, last_used: now, langs: vec![lang] });
        Some(id)
    }

    /// Marks the server for `lang` as in use (an edit, a hover, a completion).
    pub fn touch(&mut self, lang: LanguageId) {
        let now = self.clock.now();
        for s in self.servers.iter_mut().filter(|s| s.langs.iter().any(|l| same_server(*l, lang))) {
            s.last_used = now;
        }
    }

    /// Stops servers idle for longer than the limit.
    pub fn tick(&mut self) {
        let now = self.clock.now();
        let idle = self.idle;
        let (stale, alive): (Vec<_>, Vec<_>) =
            self.servers.drain(..).partition(|s| now.duration_since(s.last_used) > idle);
        self.servers = alive;
        for s in stale {
            self.spawner.kill(s.id);
        }
    }

    /// Running servers: (process id, first language it served).
    pub fn ids(&self) -> Vec<(u32, LanguageId)> {
        self.servers.iter().map(|s| (s.id, s.langs[0])).collect()
    }

    /// Stops one server (e.g. after it crashed) so the next open starts a fresh one.
    pub fn stop(&mut self, id: u32) {
        if let Some(i) = self.servers.iter().position(|s| s.id == id) {
            let s = self.servers.remove(i);
            self.spawner.kill(s.id);
        }
    }

    pub fn running(&self) -> Vec<LanguageId> {
        self.servers.iter().flat_map(|s| s.langs.iter().copied()).collect()
    }
}

/// Starts real server processes with piped stdio (the UI talks LSP over them).
#[derive(Default)]
pub struct ProcessSpawner {
    pub children: HashMap<u32, Child>,
}

impl Spawner for ProcessSpawner {
    fn spawn(&mut self, spec: &ServerSpec) -> u32 {
        let mut cmd = Command::new(&spec.program);
        zeus_core::no_console_window(&mut cmd);
        if let Some(dir) = &spec.cwd {
            cmd.current_dir(dir);
        }
        match cmd
            .args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                let id = child.id();
                zeus_core::job::adopt(id);
                self.children.insert(id, child);
                id
            }
            Err(_) => 0,
        }
    }

    fn kill(&mut self, id: u32) {
        if let Some(mut child) = self.children.remove(&id) {
            // arduino-language-server starts clangd: stop the whole tree.
            zeus_core::kill_tree(id);
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
