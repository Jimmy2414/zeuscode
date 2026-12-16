//! What ZeusCode downloads, where it goes and how it is checked (installer plan, Task 1).
use std::path::{Path, PathBuf};
use zeus_app::model::components::*;
use zeus_core::testutil::TempDir;

#[test]
fn tools_go_after_user_path() {
    let tools = Path::new(r"C:\Z\tools");
    let dirs = path_dirs(tools);
    assert_eq!(dirs[0], PathBuf::from(r"C:\Z\tools"));
    assert!(dirs.contains(&PathBuf::from(r"C:\Z\tools\git\cmd")));
    let p = with_tools_path(r"C:\Program Files\nodejs;C:\z\TOOLS", &dirs);
    assert!(p.starts_with(r"C:\Program Files\nodejs;C:\z\TOOLS;"), "{p}");
    assert_eq!(p.matches(r"tools\node").count(), 1);
    assert_eq!(with_tools_path(&p, &dirs), p, "applying twice adds nothing");
}

#[test]
fn components_arg_ignores_unknown_and_repeats() {
    let args: Vec<String> = ["zeuscode", "--components", "node,nada,git,node,"].iter().map(|s| s.to_string()).collect();
    assert_eq!(parse_components_arg(&args), Some(vec![Component::Node, Component::Git]));
    let folder: Vec<String> = ["zeuscode", r"C:\proj"].iter().map(|s| s.to_string()).collect();
    assert_eq!(parse_components_arg(&folder), None);
    let empty: Vec<String> = ["zeuscode", "--components", ""].iter().map(|s| s.to_string()).collect();
    assert_eq!(parse_components_arg(&empty), Some(vec![]));
}

#[test]
fn bad_hash_is_rejected() {
    let t = TempDir::new("hash-bad");
    let f = t.path().join("x.bin");
    std::fs::write(&f, b"hola").unwrap();
    assert!(!sha256_matches(&f, &"0".repeat(64)).unwrap());
}

#[test]
fn good_hash_is_accepted() {
    let t = TempDir::new("hash-ok");
    let f = t.path().join("x.bin");
    std::fs::write(&f, b"hola").unwrap();
    // sha256("hola")
    assert!(sha256_matches(&f, "B221D9DBB083A7F33428D7C2A3C3198AE925614D70210E28716CCAA7CD4DDB79").unwrap());
}

#[test]
fn pinned_urls_are_https_and_hashes_64_hex() {
    for c in Component::ALL {
        match pinned(c) {
            Some(p) => {
                assert!(p.url.starts_with("https://"), "{}", p.url);
                assert_eq!(p.sha256.len(), 64);
                assert!(p.sha256.chars().all(|ch| ch.is_ascii_hexdigit()));
                assert!(p.url.ends_with(p.file));
            }
            None => assert_eq!(c, Component::Claude),
        }
    }
}

#[test]
fn detect_prefers_path_then_tools() {
    let user = TempDir::new("det-user");
    let tools = TempDir::new("det-tools");
    std::fs::create_dir_all(tools.path().join("node")).unwrap();
    std::fs::write(tools.path().join("node").join("node.exe"), b"").unwrap();
    let path = user.path().to_string_lossy().to_string();
    assert_eq!(detect(Component::Node, &path, tools.path()), Some(tools.path().join("node").join("node.exe")));
    std::fs::write(user.path().join("node.exe"), b"").unwrap();
    assert_eq!(detect(Component::Node, &path, tools.path()), Some(user.path().join("node.exe")), "the user's own wins");
    assert_eq!(detect(Component::Arduino, &path, tools.path()), None);
}

#[test]
#[ignore = "downloads arduino-cli from GitHub"]
fn real_install_arduino_cli() {
    use std::sync::atomic::AtomicBool;
    let tools = TempDir::new("real-inst");
    zeus_app::components_install::download_and_unpack(Component::Arduino, tools.path(), &AtomicBool::new(false), &|_| {}).unwrap();
    let exe = tools.path().join("arduino-cli.exe");
    assert!(exe.is_file());
    let out = std::process::Command::new(&exe).arg("version").output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("1.6.0"));
    assert!(!tools.path().join(".tmp-arduino").exists());
}
