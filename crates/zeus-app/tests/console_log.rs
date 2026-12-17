use std::path::{Path, PathBuf};
use zeus_app::model::console_log::{hooked, old_console_files, install_hook, node_options, normalize_frame, parse_ndjson, Level, LogLine, LogStore};
use zeus_core::testutil::TempDir;

#[test]
fn hook_only_for_dev_start_serve_and_files() {
    assert!(hooked(None));
    for s in ["dev", "start", "serve", "serve:prod"] {
        assert!(hooked(Some(s)), "{s}");
    }
    for s in ["build", "test", "lint", "deploy"] {
        assert!(!hooked(Some(s)), "{s}");
    }
}

#[test]
fn node_options_quotes_spaces() {
    // NODE_OPTIONS reads `\` as an escape inside quotes: the path goes with `/`.
    assert_eq!(
        node_options(Some("--max-old-space-size=4096"), Path::new("C:\\Users\\Juan Pérez\\z.cjs")),
        r#"--max-old-space-size=4096 --enable-source-maps --require "C:/Users/Juan Pérez/z.cjs""#
    );
    assert_eq!(node_options(None, Path::new("C:\\z.cjs")), r#"--enable-source-maps --require "C:/z.cjs""#);
    assert_eq!(node_options(Some("  "), Path::new("C:\\z.cjs")), r#"--enable-source-maps --require "C:/z.cjs""#);
}

#[test]
fn normalize_frame_cases() {
    let root = Path::new("C:\\p");
    let n = |s: &str| normalize_frame(s, root);
    assert_eq!(n("file:///C:/p/a.js"), Some(PathBuf::from("C:\\p\\a.js")));
    assert_eq!(n("file:///C:/p/mis%20cosas/a.ts"), Some(PathBuf::from("C:\\p\\mis cosas\\a.ts")));
    assert_eq!(n("C:\\p\\src\\x.ts"), Some(PathBuf::from("C:\\p\\src\\x.ts")));
    assert_eq!(n("webpack-internal:///(rsc)/./app/page.tsx"), Some(PathBuf::from("C:\\p\\app\\page.tsx")));
    assert_eq!(n("[project]/app/page.tsx"), Some(PathBuf::from("C:\\p\\app\\page.tsx")));
    assert_eq!(n("turbopack:///[project]/app/page.tsx"), Some(PathBuf::from("C:\\p\\app\\page.tsx")));
    assert_eq!(n("node:internal/x"), None);
    assert_eq!(n("C:\\p\\node_modules\\x.js"), None);
    assert_eq!(n("C:\\p\\.next\\dev\\server\\chunks\\ssr\\x.js"), None);
    assert_eq!(n("webpack-internal:///(rsc)/./node_modules/next/x.js"), None);
}

#[test]
fn parse_ndjson_skips_bad_lines() {
    let root = Path::new("C:\\p");
    let chunk = "{\"file\":\"file:///C:/p/a.js\",\"line\":2,\"level\":\"log\",\"text\":\"hola\"}\nbasura\n{\"file\":\"node:internal/x\",\"line\":1,\"level\":\"log\",\"text\":\"x\"}\n{\"file\":\"C:\\\\p\\\\a.js\",\"line\":3,\"level\":\"error\",\"text\":\"mal\"}\n";
    let lines = parse_ndjson(chunk, root);
    assert_eq!(
        lines,
        vec![
            LogLine { file: PathBuf::from("C:\\p\\a.js"), line: 2, level: Level::Log, text: "hola".into() },
            LogLine { file: PathBuf::from("C:\\p\\a.js"), line: 3, level: Level::Error, text: "mal".into() },
        ]
    );
}

fn line(file: &str, n: u32, level: Level, text: &str) -> LogLine {
    LogLine { file: PathBuf::from(file), line: n, level, text: text.into() }
}

#[test]
fn store_keeps_last_and_counts() {
    let mut s = LogStore::default();
    for i in 0..3 {
        s.push(line("C:\\p\\a.js", 2, Level::Log, &format!("v{i}")));
    }
    s.push(line("C:\\p\\a.js", 5, Level::Error, "mal"));
    s.push(line("C:\\p\\a.js", 6, Level::Warn, "ojo"));
    let shown = s.for_file(Path::new("C:\\p\\a.js"));
    assert_eq!(
        shown,
        vec![(2, "🔹 v2 ×3".to_string(), Level::Log), (5, "❌ mal".to_string(), Level::Error), (6, "⚠️ ojo".to_string(), Level::Warn)]
    );
    // the same file written another way (case, slashes) matches
    assert_eq!(s.for_file(Path::new("c:/p/A.js")).len(), 3);
    for i in 0..10_000u32 {
        s.push(line("C:\\p\\b.js", i % 10 + 1, Level::Log, "x"));
    }
    assert_eq!(s.for_file(Path::new("C:\\p\\b.js")).len(), 10);
    s.clear_line(Path::new("C:\\p\\a.js"), 5);
    assert_eq!(s.for_file(Path::new("C:\\p\\a.js")).len(), 2);
    s.clear();
    assert!(s.for_file(Path::new("C:\\p\\a.js")).is_empty());
}

#[test]
fn install_writes_only_when_changed() {
    let t = TempDir::new("hook");
    let p = install_hook(t.path()).unwrap();
    assert!(p.ends_with("zeus-console.cjs"));
    let before = std::fs::metadata(&p).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    install_hook(t.path()).unwrap();
    assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), before);
}

fn node() -> bool {
    std::process::Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Runs node with the hook the way ZeusCode does and reads what it wrote.
fn run_hooked(t: &TempDir, script: &str) -> Vec<LogLine> {
    let hook = install_hook(&t.path().join("tools")).unwrap();
    let js = t.path().join("a.js");
    std::fs::write(&js, script).unwrap();
    let out = t.path().join("out.ndjson");
    let st = std::process::Command::new("node")
        .arg(&js)
        .env("NODE_OPTIONS", node_options(None, &hook))
        .env("ZEUS_CONSOLE_FILE", &out)
        .output()
        .unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
    parse_ndjson(&std::fs::read_to_string(&out).unwrap_or_default(), t.path())
}

#[test]
fn hook_reports_file_and_line() {
    if !node() {
        eprintln!("sin node: salteado");
        return;
    }
    let t = TempDir::new("hook run");
    let lines = run_hooked(&t, "const x = 1;\nconsole.log({ x: 1 });\nconsole.error('mal', 42);\n");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].file.ends_with("a.js"));
    assert_eq!((lines[0].line, lines[0].level, lines[0].text.as_str()), (2, Level::Log, "{ x: 1 }"));
    assert_eq!((lines[1].line, lines[1].level, lines[1].text.as_str()), (3, Level::Error, "mal 42"));
}

#[test]
fn formats_multiline_to_one_line() {
    if !node() {
        return;
    }
    let t = TempDir::new("hook multi");
    let lines = run_hooked(&t, "console.log('a\\nb');\nconsole.log('x'.repeat(500));\n");
    assert_eq!(lines[0].text, "a ⏎ b");
    assert_eq!(lines[1].text.chars().count(), 201);
    assert!(lines[1].text.ends_with('…'));
}

#[test]
fn tail_reads_appended_chunks() {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    let t = TempDir::new("tail");
    let f = t.path().join("x.ndjson");
    let stop = Arc::new(AtomicBool::new(false));
    // the file does not exist yet when the tail starts
    let rx = zeus_app::model::console_log::tail(f.clone(), stop.clone());
    std::thread::sleep(Duration::from_millis(150));
    std::fs::OpenOptions::new().create(true).append(true).open(&f).unwrap().write_all(b"uno\n").unwrap();
    std::thread::sleep(Duration::from_millis(150));
    std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(b"dos\n").unwrap();
    let mut got = String::new();
    let end = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < end && got != "uno\ndos\n" {
        if let Ok(c) = rx.recv_timeout(Duration::from_millis(100)) {
            got.push_str(&c);
        }
    }
    assert_eq!(got, "uno\ndos\n");
    stop.store(true, Ordering::Relaxed);
    // the thread ends: the channel closes
    let end = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            _ if std::time::Instant::now() > end => panic!("el hilo no terminó"),
            _ => {}
        }
    }
}

#[test]
fn tail_never_splits_a_line() {
    use std::io::Write as _;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::Duration;
    let t = TempDir::new("tail2");
    let f = t.path().join("x.ndjson");
    std::fs::write(&f, b"").unwrap();
    let rx = zeus_app::model::console_log::tail(f.clone(), Arc::new(AtomicBool::new(false)));
    let mut w = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    w.write_all(b"{\"a\":").unwrap();
    std::thread::sleep(Duration::from_millis(250));
    w.write_all(b"1}\n").unwrap();
    let c = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(c, "{\"a\":1}\n");
}

#[test]
fn huge_log_does_not_break_the_program() {
    if !node() {
        return;
    }
    let t = TempDir::new("hook huge");
    // a 300 MB string: spreading it into an array of chars would run out of memory
    let lines = run_hooked(&t, "const s = 'x'.repeat(300 * 1024 * 1024);\nconsole.log(s.length);\nconsole.log(s);\n");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].text.chars().count(), 201);
}

#[test]
fn hook_stops_writing_past_the_cap() {
    if !node() {
        return;
    }
    let t = TempDir::new("hook cap");
    // ~30 MB of logs: the file stops near the cap (20 MB) and the program still finishes
    let _ = run_hooked(&t, "const s = 'y'.repeat(190);\nfor (let i = 0; i < 150000; i++) console.log(s);\n");
    let size = std::fs::metadata(t.path().join("out.ndjson")).unwrap().len();
    assert!(size <= 21 * 1024 * 1024, "{size}");
}

#[test]
fn old_console_files_are_found() {
    let t = TempDir::new("old files");
    for n in ["zeus-console-111-0.ndjson", "zeus-console-111-3.ndjson", "zeus-console-222-0.ndjson", "otro.ndjson"] {
        std::fs::write(t.path().join(n), "").unwrap();
    }
    let mut found = old_console_files(t.path(), 222);
    found.sort();
    assert_eq!(found, vec![t.path().join("zeus-console-111-0.ndjson"), t.path().join("zeus-console-111-3.ndjson")]);
}

#[test]
fn source_map_is_read_again_after_a_rebuild() {
    if !node() {
        return;
    }
    let t = TempDir::new("hook rebuild");
    // A chunk mapped to src.ts:1, rebuilt (like Turbopack HMR) so the same call maps to src.ts:3.
    let lines = run_hooked(
        &t,
        r#"const fs = require('fs'), path = require('path'), url = require('url');
const chunk = path.join(__dirname, 'chunk.js');
const src = url.pathToFileURL(path.join(__dirname, 'src.ts')).href;
function write(mappings) {
  const map = Buffer.from(JSON.stringify({ version: 3, sources: [src], names: [], mappings })).toString('base64');
  fs.writeFileSync(chunk, 'module.exports = () => console.log("hi");\n//# sourceMappingURL=data:application/json;base64,' + map + '\n');
}
write('AAAA');
require(chunk)();
setTimeout(() => { write('AAEA'); delete require.cache[chunk]; require(chunk)(); }, 1300);
"#,
    );
    let got: Vec<(String, u32)> = lines.iter().map(|l| (l.file.file_name().unwrap().to_string_lossy().into_owned(), l.line)).collect();
    assert_eq!(got, vec![("src.ts".to_string(), 1), ("src.ts".to_string(), 3)]);
}

#[test]
fn hmr_module_evaluated_without_a_file_is_mapped() {
    if !node() {
        return;
    }
    let t = TempDir::new("hook eval");
    // Turbopack HMR re-runs the edited module with eval: its frames have no file name, only a
    // sourceURL (`chunk.js?id=…`), and the source map is registered under that URL.
    let lines = run_hooked(
        &t,
        r#"const path = require('path'), url = require('url');
const src = url.pathToFileURL(path.join(__dirname, 'app', 'page.tsx')).href;
const chunk = url.pathToFileURL(path.join(__dirname, 'chunk.js')).href + '?id=%5Bproject%5D/app/page.tsx';
const map = Buffer.from(JSON.stringify({ version: 3, sources: [src], names: [], mappings: ';;AAMA' })).toString('base64');
eval('// one\n// two\nconsole.log("hmr");\n//# sourceURL=' + chunk + '\n//# sourceMappingURL=data:application/json;base64,' + map + '\n');
"#,
    );
    let got: Vec<(String, u32, &str)> = lines.iter().map(|l| (l.file.file_name().unwrap().to_string_lossy().into_owned(), l.line, l.text.as_str())).collect();
    assert_eq!(got, vec![("page.tsx".to_string(), 7, "hmr")]);
}
