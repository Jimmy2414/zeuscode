use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::path::PathBuf;
use zeus_lsp::{language_for, spec_for, Clock, LanguageId, LspManager, ServerSpec, Spawner, ToolPaths, DEFAULT_IDLE};

#[derive(Clone)]
struct FakeClock(Rc<Cell<Instant>>);
impl FakeClock {
    fn advance(&self, s: u64) {
        self.0.set(self.0.get() + Duration::from_secs(s));
    }
}
impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.0.get()
    }
}

#[derive(Default, Clone)]
struct FakeSpawner {
    spawned: Rc<std::cell::RefCell<Vec<ServerSpec>>>,
    killed: Rc<std::cell::RefCell<Vec<u32>>>,
}
impl Spawner for FakeSpawner {
    fn spawn(&mut self, spec: &ServerSpec) -> u32 {
        self.spawned.borrow_mut().push(spec.clone());
        self.spawned.borrow().len() as u32
    }
    fn kill(&mut self, id: u32) {
        self.killed.borrow_mut().push(id);
    }
}

fn setup() -> (FakeClock, FakeSpawner, LspManager<FakeClock, FakeSpawner>) {
    let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
    let sp = FakeSpawner::default();
    let m = LspManager::new(clock.clone(), sp.clone(), DEFAULT_IDLE, |lang, dir| spec_for(lang, dir, None, &all_tools()));
    (clock, sp, m)
}

const P: &str = "C:/proj";

fn all_tools() -> ToolPaths {
    ToolPaths {
        arduino_cli: PathBuf::from(r"C:\t\arduino-cli.exe"),
        arduino_cli_config: PathBuf::from(r"C:\d\arduino-cli.yaml"),
        arduino_language_server: Some(PathBuf::from(r"C:\t\arduino-language-server.exe")),
        clangd: Some(PathBuf::from(r"C:\t\clangd.exe")),
        ts_server: Some(PathBuf::from(r"C:\t\ts\typescript-language-server.cmd")),
    }
}

#[test]
fn language_by_extension() {
    assert_eq!(language_for(Path::new("a/Blink.INO")), Some(LanguageId::Arduino));
    assert_eq!(language_for(Path::new("x.h")), Some(LanguageId::Arduino));
    assert_eq!(language_for(Path::new("x.mjs")), Some(LanguageId::JavaScript));
    assert_eq!(language_for(Path::new("x.tsx")), Some(LanguageId::TypeScript));
    assert_eq!(language_for(Path::new("README.md")), None);
}

#[test]
fn arduino_uses_language_server_with_cli_config_and_fqbn() {
    let s = spec_for(LanguageId::Arduino, Path::new(P), Some("arduino:avr:nano:cpu=atmega328old"), &all_tools()).unwrap();
    assert_eq!(s.program, r"C:\t\arduino-language-server.exe");
    let pair = |flag: &str| s.args.iter().position(|a| a == flag).map(|i| s.args[i + 1].clone());
    assert_eq!(pair("-cli").as_deref(), Some(r"C:\t\arduino-cli.exe"));
    assert_eq!(pair("-cli-config").as_deref(), Some(r"C:\d\arduino-cli.yaml"));
    assert_eq!(pair("-clangd").as_deref(), Some(r"C:\t\clangd.exe"));
    assert_eq!(pair("-fqbn").as_deref(), Some("arduino:avr:nano:cpu=atmega328old"));
    assert_eq!(s.cwd.as_deref(), Some(Path::new(P)));
}

#[test]
fn arduino_defaults_to_uno() {
    let s = spec_for(LanguageId::Arduino, Path::new(P), None, &all_tools()).unwrap();
    assert!(s.args.windows(2).any(|w| w[0] == "-fqbn" && w[1] == "arduino:avr:uno"));
}

#[test]
fn arduino_without_language_server_is_none() {
    let mut t = all_tools();
    t.arduino_language_server = None;
    assert!(spec_for(LanguageId::Arduino, Path::new(P), None, &t).is_none());
    let mut t = all_tools();
    t.clangd = None;
    assert!(spec_for(LanguageId::Arduino, Path::new(P), None, &t).is_none());
}

#[test]
fn ts_uses_stdio_and_none_when_missing() {
    let s = spec_for(LanguageId::TypeScript, Path::new(P), None, &all_tools()).unwrap();
    assert_eq!(s.args, vec!["--stdio".to_string()]);
    let mut t = all_tools();
    t.ts_server = None;
    assert!(spec_for(LanguageId::JavaScript, Path::new(P), None, &t).is_none());
}

#[test]
fn nothing_starts_until_a_file_opens() {
    let (_, sp, m) = setup();
    assert!(m.running().is_empty());
    assert!(sp.spawned.borrow().is_empty());
}

#[test]
fn unknown_file_starts_nothing() {
    let (_, sp, mut m) = setup();
    assert_eq!(m.on_file_opened(Path::new("notes.md"), Path::new(P)), None);
    assert!(sp.spawned.borrow().is_empty());
}

#[test]
fn js_and_ts_share_one_server() {
    let (_, sp, mut m) = setup();
    let a = m.on_file_opened(Path::new("a.js"), Path::new(P));
    let b = m.on_file_opened(Path::new("b.ts"), Path::new(P));
    assert_eq!(a, b);
    assert_eq!(sp.spawned.borrow().len(), 1);
    assert_eq!(sp.spawned.borrow()[0].args, vec!["--stdio".to_string()]);
}

#[test]
fn idle_server_is_killed_after_10_min() {
    let (clock, sp, mut m) = setup();
    m.on_file_opened(Path::new("blink.ino"), Path::new(P));
    clock.advance(599);
    m.tick();
    assert_eq!(m.running(), vec![LanguageId::Arduino]);
    clock.advance(2);
    m.tick();
    assert_eq!(*sp.killed.borrow(), vec![1]);
    assert!(m.running().is_empty());
}

#[test]
fn touch_keeps_alive() {
    let (clock, sp, mut m) = setup();
    m.on_file_opened(Path::new("blink.ino"), Path::new(P));
    clock.advance(500);
    m.touch(LanguageId::Arduino);
    clock.advance(500);
    m.tick();
    assert!(sp.killed.borrow().is_empty());
}

#[test]
fn touch_on_shared_server_keeps_it_alive() {
    let (clock, sp, mut m) = setup();
    m.on_file_opened(Path::new("a.js"), Path::new(P));
    clock.advance(500);
    m.touch(LanguageId::TypeScript);
    clock.advance(500);
    m.tick();
    assert!(sp.killed.borrow().is_empty());
}

#[test]
fn reopen_after_kill_respawns() {
    let (clock, sp, mut m) = setup();
    m.on_file_opened(Path::new("blink.ino"), Path::new(P));
    clock.advance(601);
    m.tick();
    m.on_file_opened(Path::new("blink.ino"), Path::new(P));
    assert_eq!(sp.spawned.borrow().len(), 2);
}

#[test]
fn ids_and_stop_one_server() {
    let (_, sp, mut m) = setup();
    let a = m.on_file_opened(Path::new("blink.ino"), Path::new(P)).unwrap();
    let b = m.on_file_opened(Path::new("a.ts"), Path::new(P)).unwrap();
    assert_eq!(m.ids(), vec![(a, LanguageId::Arduino), (b, LanguageId::TypeScript)]);
    m.stop(a);
    assert_eq!(*sp.killed.borrow(), vec![a]);
    assert_eq!(m.ids(), vec![(b, LanguageId::TypeScript)]);
}

#[test]
fn only_arduino_starts_when_the_file_opens() {
    assert!(!zeus_lsp::starts_lazily(LanguageId::Arduino));
    assert!(zeus_lsp::starts_lazily(LanguageId::TypeScript));
    assert!(zeus_lsp::starts_lazily(LanguageId::JavaScript));
}

#[test]
fn a_board_change_replaces_the_sketch_server() {
    let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
    let sp = FakeSpawner::default();
    let board: Rc<std::cell::RefCell<&'static str>> = Rc::new(std::cell::RefCell::new("arduino:avr:uno"));
    let b = board.clone();
    let mut m = LspManager::new(clock, sp.clone(), DEFAULT_IDLE, move |lang, dir| {
        spec_for(lang, dir, Some(*b.borrow()), &all_tools())
    });
    let a = m.on_file_opened(Path::new("blink.ino"), Path::new(P)).unwrap();
    let ts = m.on_file_opened(Path::new("a.ts"), Path::new(P)).unwrap();
    *board.borrow_mut() = "arduino:avr:nano:cpu=atmega328old";
    let b2 = m.on_file_opened(Path::new("blink.ino"), Path::new(P)).unwrap();
    assert_ne!(a, b2);
    assert_eq!(*sp.killed.borrow(), vec![a], "only the old sketch server stops");
    assert_eq!(m.ids(), vec![(ts, LanguageId::TypeScript), (b2, LanguageId::Arduino)]);
}
