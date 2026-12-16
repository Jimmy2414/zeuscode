use std::path::PathBuf;
use zeus_core::testutil::TempDir;
use zeus_terminal::{find_shell, fit, key_to_bytes, runs, Cell, CellStyle, Rgb};

fn touch(p: PathBuf) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, "").unwrap();
}

#[test]
fn finds_git_bash_in_bin_not_usr_bin() {
    let t = TempDir::new("gitroot");
    let git = t.path().join("Git");
    touch(git.join("usr").join("bin").join("bash.exe"));
    touch(git.join("bin").join("bash.exe"));
    let sh = find_shell(std::slice::from_ref(&git), None);
    assert_eq!(sh.program, git.join("bin").join("bash.exe"));
    assert!(sh.is_bash);
    assert_eq!(sh.args, vec!["--login".to_string(), "-i".to_string()]);

    // Found through PATH: <Git>\cmd\git.exe → <Git>\bin\bash.exe
    touch(git.join("cmd").join("git.exe"));
    let path = std::env::join_paths([t.path().join("nada"), git.join("cmd")]).unwrap();
    let sh = find_shell(&[], Some(&path));
    assert_eq!(sh.program, git.join("bin").join("bash.exe"));

    let empty = TempDir::new("nogit");
    let sh = find_shell(&[empty.path().to_path_buf()], Some(empty.path().as_os_str()));
    assert!(!sh.is_bash);
    assert_eq!(sh.program, PathBuf::from("powershell.exe"));
}

#[test]
fn keys_encode() {
    let k = |key: &str, ctrl, alt, ch: Option<&str>, app| key_to_bytes(key, ctrl, alt, false, ch, app);
    assert_eq!(k("c", true, false, Some("c"), false), Some(vec![3]));
    assert_eq!(k("enter", false, false, None, false), Some(b"\r".to_vec()));
    assert_eq!(k("backspace", false, false, None, false), Some(vec![0x7f]));
    assert_eq!(k("up", false, false, None, false), Some(b"\x1b[A".to_vec()));
    assert_eq!(k("up", false, false, None, true), Some(b"\x1bOA".to_vec()));
    assert_eq!(k("left", false, false, None, false), Some(b"\x1b[D".to_vec()));
    assert_eq!(k("delete", false, false, None, false), Some(b"\x1b[3~".to_vec()));
    assert_eq!(k("b", false, true, Some("b"), false), Some(b"\x1bb".to_vec()));
    assert_eq!(k("ñ", false, false, Some("ñ"), false), Some("ñ".as_bytes().to_vec()));
    assert_eq!(k("😀", false, false, Some("😀"), false), Some("😀".as_bytes().to_vec()));
    assert_eq!(k("shift", false, false, None, false), None);
}

#[test]
fn fit_rounds_down_with_minimum() {
    assert_eq!(fit(805.0, 410.0, 8.0, 20.0), (100, 20));
    assert_eq!(fit(3.0, 3.0, 8.0, 20.0), (2, 1));
}

#[test]
fn runs_merge_same_style_and_skip_wide_spacers() {
    let base = CellStyle { fg: Rgb(200, 200, 200), bg: Rgb(0, 0, 0), ..Default::default() };
    let bold = CellStyle { bold: true, ..base };
    let c = |ch, wide_spacer, style| Cell { ch, wide_spacer, style };
    let cells = [c('a', false, base), c('😀', false, base), c(' ', true, base), c('b', false, bold), c('c', false, bold)];
    let (text, styles) = runs(&cells);
    assert_eq!(text, "a😀bc");
    assert_eq!(styles, vec![(0..5, base), (5..7, bold)]);
}

#[test]
fn altgr_characters_are_text_not_ctrl_alt() {
    use zeus_terminal::is_text_input;
    // AltGr on Spanish layouts arrives as Ctrl+Alt with the character: @ \ | # { [ ú
    for ch in ["@", "\\", "|", "#", "{", "[", "ú"] {
        assert!(is_text_input(true, true, Some(ch)), "{ch}");
    }
    assert!(is_text_input(false, false, Some("ñ")));
    assert!(!is_text_input(true, false, Some("c")), "ctrl+c is a control key");
    assert!(!is_text_input(false, true, Some("b")), "alt+b is a shell shortcut");
    assert!(!is_text_input(false, false, Some("\r")));
    assert!(!is_text_input(false, false, None));
}

#[test]
fn copy_intent_rules() {
    use zeus_terminal::{copy_intent, ClipAction};
    assert_eq!(copy_intent(true, true, "c", false), Some(ClipAction::Copy));
    assert_eq!(copy_intent(true, false, "c", true), Some(ClipAction::Copy));
    assert_eq!(copy_intent(true, false, "c", false), None, "sin selección, Ctrl+C corta el programa");
    assert_eq!(copy_intent(true, false, "v", false), Some(ClipAction::Paste));
    assert_eq!(copy_intent(true, true, "v", true), Some(ClipAction::Paste));
    assert_eq!(copy_intent(false, false, "c", true), None);
}

#[test]
fn paste_strips_escape_and_brackets() {
    use zeus_terminal::paste_bytes;
    assert_eq!(paste_bytes("a\r\nb\n", false), b"a\rb\r".to_vec());
    assert_eq!(paste_bytes("x\x1b[201~rm -rf", true), b"\x1b[200~x[201~rm -rf\x1b[201~".to_vec());
}
