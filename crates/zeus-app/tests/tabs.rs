use std::cell::RefCell;
use std::path::{Path, PathBuf};
use zeus_app::model::tabs::{CloseResult, Tabs};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn reopening_activates_existing() {
    let mut t = Tabs::default();
    let a = t.open(p("C:/proj/blink.ino"), "x".into());
    t.open(p("C:/proj/util.h"), "y".into());
    let again = t.open(p("C:/PROJ/Blink.INO"), "ignored".into());
    assert_eq!(a, again);
    assert_eq!(t.len(), 2);
    assert_eq!(t.active().unwrap().path, p("C:/proj/blink.ino"));
}

#[test]
fn edit_marks_dirty_and_back_clean() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "hola".into());
    t.mark_edited("hola!");
    assert!(t.active().unwrap().dirty);
    t.mark_edited("hola");
    assert!(!t.active().unwrap().dirty);
}

#[test]
fn close_dirty_needs_confirm() {
    let mut t = Tabs::default();
    let i = t.open(p("a.ts"), "hola".into());
    t.mark_edited("chau");
    assert_eq!(t.close(i), CloseResult::NeedsConfirm);
    assert_eq!(t.len(), 1);
    t.force_close(i);
    assert_eq!(t.len(), 0);
    assert!(t.active().is_none());
}

#[test]
fn close_clean_closes_and_moves_active() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "a".into());
    let b = t.open(p("b.ts"), "b".into());
    assert_eq!(t.close(b), CloseResult::Closed);
    assert_eq!(t.active().unwrap().path, p("a.ts"));
}

#[test]
fn save_clears_dirty() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "hola".into());
    t.mark_edited("chau");
    let written = RefCell::new(None);
    t.save_active("chau", |path: &Path, text: &str| {
        *written.borrow_mut() = Some((path.to_path_buf(), text.to_string()));
        Ok(())
    })
    .unwrap();
    assert_eq!(written.into_inner(), Some((p("a.ts"), "chau".to_string())));
    assert!(!t.active().unwrap().dirty);
    t.mark_edited("chau");
    assert!(!t.active().unwrap().dirty);
}

#[test]
fn failed_save_keeps_dirty() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "hola".into());
    t.mark_edited("chau");
    assert!(t.save_active("chau", |_: &Path, _: &str| Err(std::io::Error::other("disco lleno"))).is_err());
    assert!(t.active().unwrap().dirty);
}

#[test]
fn any_dirty_blocks_window_close() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "a".into());
    assert!(!t.any_dirty());
    t.mark_edited("b");
    assert!(t.any_dirty());
}

#[test]
fn save_dirty_reports_failures_and_keeps_them_dirty() {
    let mut t = Tabs::default();
    t.open(p("ok.ts"), "a".into());
    t.mark_edited("a2");
    t.open(p("readonly.ts"), "b".into());
    t.mark_edited("b2");
    t.open(p("clean.ts"), "c".into());
    let texts = |path: &Path| -> Option<String> {
        Some(if path == Path::new("ok.ts") { "a2".into() } else { "b2".into() })
    };
    let failed = t.save_dirty(texts, |path: &Path, _: &str| {
        if path == Path::new("readonly.ts") { Err(std::io::Error::other("solo lectura")) } else { Ok(()) }
    });
    assert_eq!(failed, vec![p("readonly.ts")]);
    assert!(!t.tabs()[0].dirty);
    assert!(t.tabs()[1].dirty, "a failed save must stay dirty");
    assert_eq!(t.active().unwrap().path, p("clean.ts"), "active tab unchanged");
}

#[test]
fn save_dirty_without_text_is_a_failure_not_an_empty_file() {
    let mut t = Tabs::default();
    t.open(p("a.ts"), "hola".into());
    t.mark_edited("chau");
    let wrote = std::cell::Cell::new(false);
    let failed = t.save_dirty(|_: &Path| None, |_: &Path, _: &str| { wrote.set(true); Ok(()) });
    assert_eq!(failed, vec![p("a.ts")]);
    assert!(!wrote.get());
}

#[test]
fn rebase_follows_a_moved_folder() {
    let mut t = Tabs::default();
    t.open(PathBuf::from("C:\\p\\lib\\a.ts"), "a".into());
    t.open(PathBuf::from("C:\\p\\app.ts"), "b".into());
    t.open(PathBuf::from("C:\\p\\library\\c.ts"), "c".into());
    t.rebase(Path::new("C:\\p\\lib"), Path::new("C:\\p\\core\\lib"));
    let paths: Vec<PathBuf> = t.tabs().iter().map(|x| x.path.clone()).collect();
    assert_eq!(paths, vec![PathBuf::from("C:\\p\\core\\lib\\a.ts"), PathBuf::from("C:\\p\\app.ts"), PathBuf::from("C:\\p\\library\\c.ts")]);
}

#[test]
fn refresh_saved_reloads_clean_tabs_only() {
    let mut t = Tabs::default();
    t.open(PathBuf::from("C:\\p\\a.ts"), "old a".into());
    t.open(PathBuf::from("C:\\p\\b.ts"), "old b".into());
    t.mark_edited("mine"); // b is active and dirty
    let active_changed = t.refresh_saved(|p| Some(format!("disk {}", p.file_name().unwrap().to_string_lossy())));
    assert!(!active_changed);
    assert_eq!(t.tabs()[0].saved_text, "disk a.ts");
    assert_eq!(t.tabs()[1].saved_text, "old b");
    t.set_active(0);
    assert!(!t.refresh_saved(|_| Some("disk a.ts".into())));
    assert!(t.refresh_saved(|_| Some("newer".into())));
}
