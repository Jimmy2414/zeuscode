//! ⚡ CPU and RAM of ZeusCode and what it started, sampled every 2 s off the UI thread.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::model::usage::{rows, sample_system, AlarmEvent, CpuAlarm, ProcSample, UsageRow};

pub struct UsageMonitor {
    sys: Arc<Mutex<sysinfo::System>>,
    cores: f32,
    pub total: Option<UsageRow>,
    pub rows: Vec<UsageRow>,
    alarm: CpuAlarm,
    /// The watched program is above the threshold right now (shown in the bar until it drops).
    pub alarm_on: bool,
}

impl Default for UsageMonitor {
    fn default() -> Self {
        Self {
            sys: Arc::new(Mutex::new(sysinfo::System::new())),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f32,
            total: None,
            rows: Vec::new(),
            alarm: CpuAlarm::default(),
            alarm_on: false,
        }
    }
}

impl UsageMonitor {
    pub fn root() -> u32 {
        std::process::id()
    }

    /// Work to run on a background thread.
    pub fn sampler(&self) -> impl FnOnce() -> (Vec<ProcSample>, bool) + Send + 'static {
        let sys = self.sys.clone();
        move || {
            let mut sys = sys.lock().unwrap_or_else(|e| e.into_inner());
            sample_system(&mut sys)
        }
    }

    /// New samples in; returns the label of the watched row if its CPU alarm just started.
    /// Only the user's program is watched: compiling, indexing and language servers are normal work.
    pub fn update(
        &mut self,
        samples: &[ProcSample],
        labels: &HashMap<u32, String>,
        watch: Option<u32>,
        now: Instant,
    ) -> Vec<String> {
        let (total, list) = rows(Self::root(), samples, labels);
        let watched: Vec<u32> = watch.into_iter().filter(|w| list.iter().any(|r| r.pid == *w)).collect();
        self.alarm.retain(&watched);
        let mut started = Vec::new();
        for row in list.iter().filter(|r| watched.contains(&r.pid)) {
            if let Some(AlarmEvent::Started(_)) = self.alarm.update(row.pid, row.cpu, now) {
                started.push(row.label.clone());
            }
        }
        self.alarm_on = watched.iter().any(|p| self.alarm.is_firing(*p));
        self.total = Some(total);
        self.rows = list;
        started
    }

    /// % of the whole machine, like Task Manager.
    pub fn machine_cpu(&self, row: &UsageRow) -> f32 {
        row.cpu / self.cores
    }

    pub fn bar_text(&self) -> String {
        match &self.total {
            Some(t) => {
                let warn = if self.alarm_on { " ⚠" } else { "" };
                format!("⚡ CPU {:.0}% · RAM {} MB{warn}", self.machine_cpu(t), t.ram_mb)
            }
            None => "⚡ …".to_string(),
        }
    }
}
