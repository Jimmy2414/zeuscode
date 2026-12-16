use std::collections::HashMap;
use std::time::{Duration, Instant};
use zeus_app::model::usage::{rows, AlarmEvent, CpuAlarm, ProcSample};

fn p(pid: u32, parent: Option<u32>, name: &str, cpu: f32, mb: u64) -> ProcSample {
    ProcSample { pid, parent, name: name.into(), cpu, ram_bytes: mb * 1024 * 1024 }
}

fn tree() -> Vec<ProcSample> {
    vec![
        p(1, None, "zeuscode.exe", 2.0, 90),
        p(10, Some(1), "cmd.exe", 0.0, 4),
        p(11, Some(10), "node.exe", 30.0, 60),
        p(20, Some(1), "arduino-language-server.exe", 1.0, 20),
        p(21, Some(20), "clangd.exe", 5.0, 150),
        p(99, Some(7), "chrome.exe", 50.0, 900),
    ]
}

#[test]
fn sums_grandchildren_into_direct_child() {
    let labels = HashMap::from([(10, "Programa".to_string())]);
    let (_, list) = rows(1, &tree(), &labels);
    let prog = list.iter().find(|r| r.pid == 10).unwrap();
    assert_eq!(prog.label, "Programa");
    assert_eq!(prog.ram_mb, 64);
    assert!((prog.cpu - 30.0).abs() < 0.01);
    let lsp = list.iter().find(|r| r.pid == 20).unwrap();
    assert_eq!(lsp.label, "arduino-language-server.exe", "unlabeled children use the process name");
    assert_eq!(lsp.ram_mb, 170);
}

#[test]
fn foreign_processes_are_excluded() {
    let (total, list) = rows(1, &tree(), &HashMap::new());
    assert!(list.iter().all(|r| r.pid != 99));
    assert_eq!(total.ram_mb, 90 + 4 + 60 + 20 + 150);
}

#[test]
fn editor_row_first_and_total_sums_all() {
    let labels = HashMap::from([(1, "Editor".to_string())]);
    let (total, list) = rows(1, &tree(), &labels);
    assert_eq!(list[0].pid, 1);
    assert_eq!(list[0].label, "Editor");
    assert_eq!(list[0].ram_mb, 90);
    assert!((total.cpu - 38.0).abs() < 0.01);
    assert_eq!(list.len(), 3);
}

#[test]
fn alarm_fires_once_after_30s_over_80() {
    let mut a = CpuAlarm::default();
    let t0 = Instant::now();
    let mut events = vec![];
    for s in 0..=40 {
        if let Some(e) = a.update(11, 95.0, t0 + Duration::from_secs(s)) {
            events.push((s, e));
        }
    }
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, AlarmEvent::Started(11));
    assert!(events[0].0 >= 30 && events[0].0 <= 31);
}

#[test]
fn alarm_clears_when_cpu_drops() {
    let mut a = CpuAlarm::default();
    let t0 = Instant::now();
    for s in 0..=31 {
        a.update(11, 95.0, t0 + Duration::from_secs(s));
    }
    assert_eq!(a.update(11, 10.0, t0 + Duration::from_secs(32)), Some(AlarmEvent::Cleared(11)));
    assert_eq!(a.update(11, 10.0, t0 + Duration::from_secs(33)), None);
}

#[test]
fn short_spike_does_not_alarm() {
    let mut a = CpuAlarm::default();
    let t0 = Instant::now();
    for s in 0..20 {
        assert_eq!(a.update(11, 99.0, t0 + Duration::from_secs(s)), None);
    }
    assert_eq!(a.update(11, 5.0, t0 + Duration::from_secs(20)), None);
    for s in 21..45 {
        assert_eq!(a.update(11, 99.0, t0 + Duration::from_secs(s)), None, "window restarts after a dip");
    }
}

#[test]
fn recognizes_dev_servers_by_command_line() {
    use zeus_app::model::usage::is_dev_server;
    let cmd = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    assert!(is_dev_server(&cmd(r"C:\nvm4w\nodejs\node.exe C:\app\node_modules\next\dist\bin\next dev")));
    assert!(is_dev_server(&cmd(r"node C:\app\node_modules\next\dist\server\lib\start-server.js")));
    assert!(is_dev_server(&cmd(r"node C:\app\node_modules\vite\bin\vite.js")));
    assert!(is_dev_server(&cmd("node /app/node_modules/.bin/next dev --turbopack")));
    assert!(!is_dev_server(&cmd(r"node C:\app\node_modules\next\dist\bin\next build")), "build is not a dev server");
    assert!(!is_dev_server(&cmd(r"node C:\scratch\hola.js")));
    assert!(!is_dev_server(&cmd(r"C:\tools\ts\typescript-language-server --stdio")));
}

#[test]
fn alarm_forgets_processes_that_ended() {
    use std::time::{Duration, Instant};
    let mut a = CpuAlarm::default();
    let t0 = Instant::now();
    assert_eq!(a.update(7, 99.0, t0), None);
    assert_eq!(a.update(7, 99.0, t0 + Duration::from_secs(31)), Some(AlarmEvent::Started(7)));
    assert!(a.is_firing(7));
    // pid 7 ended; Windows may hand the number to a new process.
    a.retain(&[]);
    assert!(!a.is_firing(7));
    assert_eq!(a.update(7, 99.0, t0 + Duration::from_secs(40)), None, "a reused pid starts a fresh window");
}
