//! CPU and RAM of ZeusCode and the processes it started.
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct ProcSample {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub cpu: f32,
    pub ram_bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageRow {
    pub pid: u32,
    pub label: String,
    pub cpu: f32,
    pub ram_mb: u64,
}

fn descendants(pid: u32, children: &HashMap<u32, Vec<u32>>, out: &mut Vec<u32>, seen: &mut HashSet<u32>) {
    for &c in children.get(&pid).into_iter().flatten() {
        if seen.insert(c) {
            out.push(c);
            descendants(c, children, out, seen);
        }
    }
}

/// (total, rows): the editor itself first, then one row per direct child with its whole subtree summed.
pub fn rows(root_pid: u32, samples: &[ProcSample], labels: &HashMap<u32, String>) -> (UsageRow, Vec<UsageRow>) {
    let by_pid: HashMap<u32, &ProcSample> = samples.iter().map(|s| (s.pid, s)).collect();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for s in samples {
        if let Some(p) = s.parent {
            if p != s.pid {
                children.entry(p).or_default().push(s.pid);
            }
        }
    }
    let row = |pid: u32, pids: &[u32]| {
        let (cpu, ram) = pids.iter().filter_map(|p| by_pid.get(p)).fold((0.0f32, 0u64), |(c, r), s| (c + s.cpu, r + s.ram_bytes));
        let label = labels.get(&pid).cloned().or_else(|| by_pid.get(&pid).map(|s| s.name.clone())).unwrap_or_default();
        UsageRow { pid, label, cpu, ram_mb: ram / (1024 * 1024) }
    };
    let mut list = vec![row(root_pid, &[root_pid])];
    let mut all = vec![root_pid];
    let mut direct: Vec<u32> = children.get(&root_pid).cloned().unwrap_or_default();
    direct.sort_unstable();
    for c in direct {
        let mut tree = vec![c];
        let mut seen = HashSet::from([root_pid, c]);
        descendants(c, &children, &mut tree, &mut seen);
        all.extend(&tree);
        list.push(row(c, &tree));
    }
    (row(root_pid, &all), list)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmEvent {
    Started(u32),
    Cleared(u32),
}

/// Warns once when a process stays above `threshold` % CPU for `window`.
#[derive(Debug)]
pub struct CpuAlarm {
    threshold: f32,
    window: Duration,
    over_since: HashMap<u32, Instant>,
    firing: HashSet<u32>,
}

impl Default for CpuAlarm {
    fn default() -> Self {
        Self { threshold: 80.0, window: Duration::from_secs(30), over_since: HashMap::new(), firing: HashSet::new() }
    }
}

impl CpuAlarm {
    pub fn update(&mut self, pid: u32, cpu: f32, now: Instant) -> Option<AlarmEvent> {
        if cpu < self.threshold {
            self.over_since.remove(&pid);
            return self.firing.remove(&pid).then_some(AlarmEvent::Cleared(pid));
        }
        let since = *self.over_since.entry(pid).or_insert(now);
        if now.duration_since(since) >= self.window && self.firing.insert(pid) {
            return Some(AlarmEvent::Started(pid));
        }
        None
    }
}

impl CpuAlarm {
    pub fn is_firing(&self, pid: u32) -> bool {
        self.firing.contains(&pid)
    }

    /// Keeps only `alive` pids: Windows reuses process ids quickly.
    pub fn retain(&mut self, alive: &[u32]) {
        self.over_since.retain(|p, _| alive.contains(p));
        self.firing.retain(|p| alive.contains(p));
    }
}

/// Reads every process once (cheap enough every 2 s). The only code that touches `sysinfo`.
/// Also says whether a Next/Vite dev server is running anywhere on the machine.
pub fn sample_system(sys: &mut sysinfo::System) -> (Vec<ProcSample>, bool) {
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_cmd(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    let mut dev = false;
    let samples = sys
        .processes()
        .values()
        .map(|p| {
            if !dev && p.name().to_string_lossy().to_lowercase().starts_with("node") {
                let cmd: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect();
                dev = is_dev_server(&cmd);
            }
            ProcSample {
                pid: p.pid().as_u32(),
                parent: p.parent().map(|x| x.as_u32()),
                name: p.name().to_string_lossy().into_owned(),
                // % of one core (a busy single-threaded loop reads ~100). The panel divides by the
                // core count for display; the alarm uses this raw value.
                cpu: p.cpu_usage(),
                ram_bytes: p.memory(),
            }
        })
        .collect();
    (samples, dev)
}

/// True for a JS dev server (Next, Vite): while one runs, the TypeScript server stays off to save RAM.
pub fn is_dev_server(cmd: &[String]) -> bool {
    let norm: Vec<String> = cmd.iter().map(|a| a.replace('\\', "/").to_lowercase()).collect();
    let has = |needle: &str| norm.iter().any(|a| a.contains(needle));
    let next_cli = norm.iter().position(|a| a.ends_with("/next/dist/bin/next") || a.ends_with("/.bin/next"));
    let next_dev = next_cli.is_some_and(|i| norm.get(i + 1).is_some_and(|a| a == "dev"));
    next_dev || has("/next/dist/server/lib/start-server.js") || has("/vite/bin/vite.js")
}
