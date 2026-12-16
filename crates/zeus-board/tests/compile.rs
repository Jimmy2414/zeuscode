use std::path::PathBuf;
use zeus_board::{build_dir, check_sketch_layout, compile, generate_compile_db, parse_gcc_errors, BoardError};
use zeus_core::testutil::TempDir;
use zeus_core::{CmdOutput, FakeRunner, Severity};

#[test]
fn parses_error_with_spaces_and_accents() {
    let s = "C:\\Users\\Juan Muñoz\\OneDrive\\Escritorio\\mi sketch\\mi sketch.ino:13:5: error: expected ';' before '}' token\r\n";
    let d = &parse_gcc_errors(s)[0];
    assert_eq!(d.path, PathBuf::from("C:\\Users\\Juan Muñoz\\OneDrive\\Escritorio\\mi sketch\\mi sketch.ino"));
    assert_eq!((d.line, d.column), (13, 5));
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.message, "expected ';' before '}' token");
}

#[test]
fn parses_warning_and_note() {
    let s = "a.ino:2:1: warning: unused variable 'x'\nb.h:7:3: note: declared here\n";
    let v = parse_gcc_errors(s);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].severity, Severity::Warning);
    assert_eq!(v[1].severity, Severity::Note);
    assert_eq!(v[1].path, PathBuf::from("b.h"));
}

#[test]
fn ignores_non_diagnostic_lines() {
    assert!(parse_gcc_errors("Sketch uses 924 bytes (3%) of program storage space.\nIn function 'void loop()':\n").is_empty());
}

#[test]
fn sketch_name_mismatch() {
    let t = TempDir::new("blink");
    std::fs::write(t.path().join("otro.ino"), "").unwrap();
    match check_sketch_layout(t.path()) {
        Err(BoardError::SketchNameMismatch { folder, ino }) => {
            assert_eq!(folder, "blink");
            assert_eq!(ino, "otro.ino");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn sketch_layout_ok_returns_main_ino() {
    let t = TempDir::new("mi sketch");
    std::fs::write(t.path().join("mi sketch.ino"), "").unwrap();
    assert_eq!(check_sketch_layout(t.path()).unwrap(), t.path().join("mi sketch.ino"));
}

#[test]
fn build_dir_is_inside_project() {
    let t = TempDir::new("blink");
    assert_eq!(build_dir(t.path()), t.path().join(".zeuscode").join("build"));
}

fn sketch() -> TempDir {
    let t = TempDir::new("blink");
    std::fs::write(t.path().join("blink.ino"), "").unwrap();
    t
}

#[test]
fn compile_failure_returns_diagnostics() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], CmdOutput { status: 1, stdout: String::new(), stderr: "blink.ino:3:1: error: 'x' was not declared\n".into() });
    match compile(&f, t.path(), "arduino:avr:uno") {
        Err(BoardError::Compile(v)) => assert_eq!(v.len(), 1),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn compile_ok_passes_fqbn_and_build_path() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], CmdOutput::default());
    compile(&f, t.path(), "arduino:avr:uno").unwrap();
    let a = &f.calls()[0].1;
    assert!(a.windows(2).any(|w| w[0] == "--fqbn" && w[1] == "arduino:avr:uno"));
    assert!(a.windows(2).any(|w| w[0] == "--build-path" && w[1] == build_dir(t.path()).to_string_lossy()));
}

#[test]
fn compile_db_uses_flag() {
    let t = sketch();
    let f = FakeRunner::new();
    f.expect("arduino-cli", &["compile"], CmdOutput::default());
    let p = generate_compile_db(&f, t.path(), "arduino:avr:uno").unwrap();
    assert_eq!(p, build_dir(t.path()).join("compile_commands.json"));
    let a = &f.calls()[0].1;
    assert!(a.contains(&"--only-compilation-database".to_string()));
    assert!(a.contains(&"--build-path".to_string()));
}

#[test]
fn compile_failure_without_line_info_keeps_raw_text() {
    let t = sketch();
    let f = FakeRunner::new();
    let raw = "region `text' overflowed by 120 bytes\ncollect2.exe: error: ld returned 1 exit status\n";
    f.expect("arduino-cli", &["compile"], CmdOutput { status: 1, stdout: String::new(), stderr: raw.into() });
    match compile(&f, t.path(), "arduino:avr:uno") {
        Err(BoardError::CompileRaw(s)) => assert!(s.contains("overflowed")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn board_errors_have_spanish_text() {
    use zeus_core::{Lang, ToolError};
    let e = BoardError::SketchNameMismatch { folder: "blink".into(), ino: "otro.ino".into() };
    assert_eq!(e.message(Lang::Es), "El archivo .ino principal tiene que llamarse igual que su carpeta (blink.ino, encontré otro.ino)");
    let e = BoardError::Tool(ToolError::ToolMissing("arduino-cli".into()));
    assert_eq!(e.message(Lang::Es), "Falta una herramienta de ZeusCode (arduino-cli). Reinstalá ZeusCode para recuperarla.");
    let e = BoardError::SketchNameMismatch { folder: "vacia".into(), ino: String::new() };
    assert_eq!(e.message(Lang::Es), "Esta carpeta no tiene un sketch: creá vacia.ino");
}

#[test]
fn dot_folder_uses_real_name() {
    let t = TempDir::new("blink");
    std::fs::write(t.path().join("blink.ino"), "").unwrap();
    let prev = std::env::current_dir().unwrap();
    std::env::set_current_dir(t.path()).unwrap();
    let r = check_sketch_layout(std::path::Path::new("."));
    std::env::set_current_dir(prev).unwrap();
    assert!(r.unwrap().ends_with("blink.ino"));
}
