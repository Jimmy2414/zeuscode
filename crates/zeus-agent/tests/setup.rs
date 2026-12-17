use std::ffi::OsString;
use std::path::{Path, PathBuf};
use zeus_agent::setup::{install_args, launch_command, launch_command_with_env, tools_dir, ADAPTER_PACKAGE};

#[test]
fn tools_dir_is_under_zeuscode() {
    assert_eq!(tools_dir(Path::new(r"C:\L")), PathBuf::from(r"C:\L\ZeusCode\tools\acp"));
}

#[test]
fn install_args_pin_version() {
    let tools = Path::new(r"C:\Juan Pérez\acp");
    let args = install_args(tools);
    assert_eq!(args.last().unwrap(), &OsString::from("@agentclientprotocol/claude-agent-acp@0.118.1"));
    assert_eq!(ADAPTER_PACKAGE, "@agentclientprotocol/claude-agent-acp@0.118.1");
    let i = args.iter().position(|a| a == "--prefix").unwrap();
    assert_eq!(args[i + 1], OsString::from(tools));
}

#[test]
fn launch_keeps_paths_with_spaces() {
    let cmd = launch_command(Path::new(r"C:\n\node.exe"), Path::new(r"C:\Juan Pérez\acp"), Path::new(r"C:\a b é"), None);
    assert_eq!(cmd.get_program(), Path::new(r"C:\n\node.exe").as_os_str());
    let args: Vec<_> = cmd.get_args().collect();
    assert_eq!(args.len(), 1);
    let a = args[0].to_string_lossy();
    assert!(a.ends_with(r"dist\index.js"), "{a}");
    assert!(a.contains("Juan Pérez"), "{a}");
    assert_eq!(cmd.get_current_dir(), Some(Path::new(r"C:\a b é")));
}

fn claude_env(cmd: &std::process::Command) -> Option<std::ffi::OsString> {
    cmd.get_envs().find(|(k, _)| *k == "CLAUDE_CODE_EXECUTABLE").and_then(|(_, v)| v.map(|v| v.to_owned()))
}

const NODE: &str = r"C:\n\node.exe";
const TOOLS: &str = r"C:\t\acp";
const CWD: &str = r"C:\w";
const CLAUDE: &str = r"C:\x y\claude.exe";

#[test]
fn launch_sets_claude_executable_when_given() {
    // Pure variant: the process env does not define it.
    let cmd = launch_command_with_env(Path::new(NODE), Path::new(TOOLS), Path::new(CWD), Some(Path::new(CLAUDE)), false);
    assert_eq!(claude_env(&cmd), Some(OsString::from(CLAUDE)));
    // The public one: set unless the test process already defines it.
    let cmd = launch_command(Path::new(NODE), Path::new(TOOLS), Path::new(CWD), Some(Path::new(CLAUDE)));
    if std::env::var_os("CLAUDE_CODE_EXECUTABLE").is_none() {
        assert_eq!(claude_env(&cmd), Some(OsString::from(CLAUDE)));
    } else {
        assert_eq!(claude_env(&cmd), None);
    }
}

#[test]
fn launch_does_not_override_existing_claude_executable() {
    let cmd = launch_command_with_env(Path::new(NODE), Path::new(TOOLS), Path::new(CWD), Some(Path::new(CLAUDE)), true);
    assert_eq!(claude_env(&cmd), None);
}

#[test]
fn launch_keeps_bundled_cli_without_claude() {
    let cmd = launch_command(Path::new(NODE), Path::new(TOOLS), Path::new(CWD), None);
    assert_eq!(claude_env(&cmd), None);
}

// ---- 2A.1: versions, adapter version, claude lookup ----
use zeus_agent::setup::{
    adapter_outdated, claude_install_line, find_claude_in, installed_adapter_version, is_outdated, parse_claude_version,
};
use zeus_core::testutil::TempDir;

#[test]
fn parses_claude_version() {
    assert_eq!(parse_claude_version("2.1.347 (Claude Code)\n"), Some((2, 1, 347)));
}

#[test]
fn unparsable_version_is_unknown() {
    assert_eq!(parse_claude_version("hello"), None);
    assert_eq!(parse_claude_version(""), None);
}

#[test]
fn outdated_below_min() {
    assert!(is_outdated((2, 1, 299)));
    assert!(!is_outdated((2, 1, 300)));
    assert!(!is_outdated((2, 1, 347)));
    assert!(!is_outdated((3, 0, 0)));
}

fn write_adapter_pkg(tools: &Path, version: &str) {
    let d = tools.join("node_modules").join("@agentclientprotocol").join("claude-agent-acp");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("package.json"), format!(r#"{{"name":"x","version":"{version}"}}"#)).unwrap();
}

#[test]
fn reads_adapter_version() {
    let t = TempDir::new("acp");
    assert_eq!(installed_adapter_version(t.path()), None);
    write_adapter_pkg(t.path(), "0.23.1");
    assert_eq!(installed_adapter_version(t.path()).as_deref(), Some("0.23.1"));
}

#[test]
fn adapter_outdated_when_versions_differ() {
    let t = TempDir::new("acp");
    assert!(!adapter_outdated(t.path()), "not installed is not outdated");
    write_adapter_pkg(t.path(), "0.20.0");
    assert!(adapter_outdated(t.path()));
    write_adapter_pkg(t.path(), "0.118.1");
    assert!(!adapter_outdated(t.path()));
}

#[test]
fn install_line_is_official() {
    assert!(claude_install_line().contains("claude.ai/install"));
}

#[cfg(windows)]
#[test]
fn finds_claude_exe_on_path_and_skips_shims() {
    let t = TempDir::new("w");
    let (a, b) = (t.path().join("a"), t.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("claude"), "#!/bin/sh").unwrap();
    std::fs::write(a.join("claude.cmd"), "@echo").unwrap();
    std::fs::write(b.join("claude.exe"), "").unwrap();
    let path = std::env::join_paths([&a, &b]).unwrap();
    assert_eq!(find_claude_in(&path, None), Some(b.join("claude.exe")));
}

#[cfg(windows)]
#[test]
fn finds_claude_in_local_bin() {
    let t = TempDir::new("w");
    let a = t.path().join("a");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("claude"), "#!/bin/sh").unwrap();
    let home = t.path().join("home");
    let bin = home.join(".local").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let path = std::env::join_paths([&a]).unwrap();
    assert_eq!(find_claude_in(&path, Some(&home)), None, "no exe anywhere");
    std::fs::write(bin.join("claude.exe"), "").unwrap();
    assert_eq!(find_claude_in(&path, Some(&home)), Some(bin.join("claude.exe")));
    assert_eq!(find_claude_in(&path, None), None);
}

#[test]
fn find_codex_in_path() {
    let dir = std::env::temp_dir().join(format!("zeus-codex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = std::env::join_paths([dir.clone()]).unwrap();
    assert_eq!(zeus_agent::setup::find_codex_in(&path), None);
    std::fs::write(dir.join("codex-acp.exe"), b"").unwrap();
    assert_eq!(zeus_agent::setup::find_codex_in(&path), Some(dir.join("codex-acp.exe")));
}
