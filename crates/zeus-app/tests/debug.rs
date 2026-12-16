//! 🐞 Breakpoints (F9) per file.
use std::path::{Path, PathBuf};
use zeus_app::model::debug::*;

#[test]
fn toggle_adds_and_removes() {
    let mut b = Breakpoints::default();
    let f = Path::new(r"C:\p\app.js");
    assert!(b.toggle(f, 3), "added");
    assert!(b.toggle(f, 7));
    assert_eq!(b.lines(f), vec![3, 7]);
    assert!(!b.toggle(f, 3), "removed");
    assert_eq!(b.lines(f), vec![7]);
}

#[test]
fn same_file_any_case_or_slash() {
    let mut b = Breakpoints::default();
    b.toggle(Path::new(r"C:\P\App.js"), 2);
    assert_eq!(b.lines(Path::new("c:/p/app.js")), vec![2]);
}

#[test]
fn all_lists_files_with_lines() {
    let mut b = Breakpoints::default();
    b.toggle(Path::new(r"C:\p\a.js"), 1);
    b.toggle(Path::new(r"C:\p\a.js"), 1);
    b.toggle(Path::new(r"C:\p\b.js"), 4);
    assert_eq!(b.all(), vec![(PathBuf::from(r"C:\p\b.js"), vec![4])], "files left without lines are dropped");
}

#[test]
fn debuggable_files() {
    assert!(can_debug(Path::new("a.js")));
    assert!(can_debug(Path::new("a.mjs")));
    assert!(can_debug(Path::new("a.ts")));
    assert!(!can_debug(Path::new("a.ino")));
}
