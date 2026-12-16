//! The debugger against real node: break on a line, read variables, continue, step, stop.
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use zeus_debug::cdp::{listening_url, path_to_url, url_to_path};
use zeus_debug::{DebugEvent, DebugSession};

fn script(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zeus-debug-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("app.js");
    std::fs::write(&f, text).unwrap();
    f
}

fn until(rx: &Receiver<DebugEvent>, mut f: impl FnMut(&DebugEvent) -> bool) -> DebugEvent {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let ev = rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("event in time");
        if f(&ev) {
            return ev;
        }
    }
}

#[test]
fn urls_and_paths() {
    assert_eq!(listening_url("Debugger listening on ws://127.0.0.1:9229/ab-cd"), Some("ws://127.0.0.1:9229/ab-cd".into()));
    let p = PathBuf::from(r"C:\a b\x.js");
    assert_eq!(path_to_url(&p), "file:///C:/a%20b/x.js");
    assert_eq!(url_to_path("file:///C:/a%20b/x.js"), Some(p));
}

#[test]
fn breaks_reads_variables_continues_and_stops() {
    let f = script("bp", "let total = 0;\nfor (let i = 0; i < 3; i++) {\n  total += i;\n}\nconsole.log('fin', total);\n");
    let (s, rx) = DebugSession::launch_node(&f, vec![(f.clone(), vec![3])]).expect("launch");
    let DebugEvent::Paused { frames, .. } = until(&rx, |e| matches!(e, DebugEvent::Paused { .. })) else { unreachable!() };
    assert_eq!(frames[0].line, 3);
    assert_eq!(frames[0].path.as_deref().map(|p| p.to_string_lossy().to_lowercase()), Some(f.to_string_lossy().to_lowercase()));
    let mut names = Vec::new();
    for (_, obj) in &frames[0].scopes {
        s.variables(obj);
        if let DebugEvent::Variables { vars, .. } = until(&rx, |e| matches!(e, DebugEvent::Variables { .. })) {
            names.extend(vars.into_iter().map(|v| format!("{}={}", v.name, v.value)));
        }
    }
    assert!(names.iter().any(|n| n == "i=0"), "{names:?}");
    assert!(names.iter().any(|n| n == "total=0"), "{names:?}");
    s.resume();
    let DebugEvent::Paused { frames, .. } = until(&rx, |e| matches!(e, DebugEvent::Paused { .. })) else { unreachable!() };
    assert_eq!(frames[0].line, 3, "second iteration");
    s.step_over();
    let DebugEvent::Paused { frames, .. } = until(&rx, |e| matches!(e, DebugEvent::Paused { .. })) else { unreachable!() };
    assert_eq!(frames[0].line, 2, "step over goes back to the loop header");
    s.stop();
    until(&rx, |e| matches!(e, DebugEvent::Exited(_)));
}

#[test]
fn without_breakpoints_it_runs_to_the_end() {
    let f = script("run", "console.log('hola zeus');\n");
    let (_s, rx) = DebugSession::launch_node(&f, vec![]).expect("launch");
    until(&rx, |e| matches!(e, DebugEvent::Output(l) if l.contains("hola zeus")));
    until(&rx, |e| matches!(e, DebugEvent::Exited(_)));
}
