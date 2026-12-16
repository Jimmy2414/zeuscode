use std::path::PathBuf;
use zeus_core::testutil::TempDir;
use zeus_lsp::find_tools;

fn touch(p: &std::path::Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, "").unwrap();
}

#[test]
fn finds_tools_in_first_dir_that_has_them() {
    let a = TempDir::new("toolsA");
    let b = TempDir::new("toolsB");
    touch(&b.path().join("arduino-language-server.exe"));
    touch(&b.path().join("clangd.exe"));
    touch(&a.path().join("clangd.exe"));
    touch(&a.path().join("arduino-cli.exe"));
    let t = find_tools(&[a.path().to_path_buf(), b.path().to_path_buf()], &PathBuf::from(r"C:\data"));
    assert_eq!(t.clangd, Some(a.path().join("clangd.exe")));
    assert_eq!(t.arduino_language_server, Some(b.path().join("arduino-language-server.exe")));
    assert_eq!(t.arduino_cli, a.path().join("arduino-cli.exe"));
    assert_eq!(t.arduino_cli_config, PathBuf::from(r"C:\data").join("arduino-cli.yaml"));
}

#[test]
fn ts_prefers_bundled_server() {
    let a = TempDir::new("toolsTS");
    let bundled = a.path().join(r"ts\node_modules\.bin\typescript-language-server.cmd");
    touch(&bundled);
    let t = find_tools(&[a.path().to_path_buf()], &PathBuf::from(r"C:\data"));
    assert_eq!(t.ts_server, Some(bundled));
}

#[test]
fn missing_tools_are_none() {
    let a = TempDir::new("toolsEmpty");
    let t = find_tools(&[a.path().to_path_buf()], &PathBuf::from(r"C:\data"));
    assert_eq!(t.arduino_language_server, None);
    assert_eq!(t.clangd, None);
}
