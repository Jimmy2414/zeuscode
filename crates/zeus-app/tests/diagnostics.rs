use std::path::{Path, PathBuf};
use zeus_app::model::diagnostics::{first_error, marks_for};
use zeus_core::{Diagnostic, Severity};

fn d(path: &str, line: u32, col: u32, sev: Severity) -> Diagnostic {
    Diagnostic { path: PathBuf::from(path), line, column: col, severity: sev, message: format!("m{line}") }
}

const DIR: &str = "C:\\Users\\Juan Muñoz\\mi sketch";

#[test]
fn one_based_to_zero_based() {
    let m = marks_for(Path::new("C:\\Users\\Juan Muñoz\\mi sketch\\mi sketch.ino"), Path::new(DIR), &[d("C:\\Users\\Juan Muñoz\\mi sketch\\mi sketch.ino", 13, 5, Severity::Error)]);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].line0, m[0].col0, m[0].end_col0), (12, 4, 5));
    assert_eq!(m[0].message, "m13");
}

#[test]
fn relative_and_case_insensitive_paths_match() {
    let m = marks_for(Path::new("C:\\Users\\Juan Muñoz\\mi sketch\\Blink.ino"), Path::new(DIR), &[d("blink.INO", 2, 1, Severity::Warning)]);
    assert_eq!(m.len(), 1);
}

#[test]
fn build_copy_maps_to_ino() {
    let m = marks_for(
        Path::new("C:\\Users\\Juan Muñoz\\mi sketch\\mi sketch.ino"),
        Path::new(DIR),
        &[d("C:\\Users\\Juan Muñoz\\mi sketch\\.zeuscode\\build\\sketch\\mi sketch.ino.cpp", 7, 3, Severity::Error)],
    );
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].line0, 6);
}

#[test]
fn other_files_are_excluded() {
    let m = marks_for(Path::new("C:\\x\\blink.ino"), Path::new("C:\\x"), &[d("C:\\x\\util.h", 1, 1, Severity::Error)]);
    assert!(m.is_empty());
}

#[test]
fn zero_column_does_not_underflow() {
    let m = marks_for(Path::new("C:\\x\\a.ino"), Path::new("C:\\x"), &[d("a.ino", 0, 0, Severity::Error)]);
    assert_eq!((m[0].line0, m[0].col0, m[0].end_col0), (0, 0, 1));
}

#[test]
fn first_error_skips_warnings() {
    let v = [d("a.ino", 1, 1, Severity::Warning), d("b.h", 9, 2, Severity::Error)];
    assert_eq!(first_error(&v).unwrap().line, 9);
    assert!(first_error(&v[..1]).is_none());
}
