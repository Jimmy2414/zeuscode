//! Where the ACP adapter lives and how to install and launch it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const ADAPTER_PACKAGE: &str = "@agentclientprotocol/claude-agent-acp@0.118.1";

/// The adapter's npm scope (`@zed-industries` up to 0.23; it moved to `@agentclientprotocol`, which
/// also brought Claude Code's auto mode).
const ADAPTER_SCOPE: &str = "@agentclientprotocol";

/// `<local_app_data>\ZeusCode\tools\acp`
pub fn tools_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join("ZeusCode").join("tools").join("acp")
}

/// `<tools>\node_modules\@agentclientprotocol\claude-agent-acp\dist\index.js`
pub fn adapter_entry(tools: &Path) -> PathBuf {
    tools.join("node_modules").join(ADAPTER_SCOPE).join("claude-agent-acp").join("dist").join("index.js")
}

pub fn adapter_installed(tools: &Path) -> bool {
    adapter_entry(tools).is_file()
}

/// Arguments for `npm`: `install --prefix <tools> <ADAPTER_PACKAGE>`.
pub fn install_args(tools: &Path) -> Vec<OsString> {
    vec!["install".into(), "--prefix".into(), tools.as_os_str().to_owned(), ADAPTER_PACKAGE.into()]
}

/// `node <entry>` with the given cwd, piped stdio and no console window.
/// With `claude`, the adapter uses that Claude Code instead of its bundled
/// (old) copy, unless `CLAUDE_CODE_EXECUTABLE` is already defined.
pub fn launch_command(node: &Path, tools: &Path, cwd: &Path, claude: Option<&Path>) -> Command {
    launch_command_with_env(node, tools, cwd, claude, std::env::var_os("CLAUDE_CODE_EXECUTABLE").is_some())
}

/// Like [`launch_command`], with "the process env already defines
/// `CLAUDE_CODE_EXECUTABLE`" given explicitly (pure, testable).
pub fn launch_command_with_env(node: &Path, tools: &Path, cwd: &Path, claude: Option<&Path>, env_defined: bool) -> Command {
    let mut cmd = Command::new(node);
    cmd.arg(adapter_entry(tools)).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let (Some(claude), false) = (claude, env_defined) {
        cmd.env("CLAUDE_CODE_EXECUTABLE", claude);
    }
    zeus_core::no_console_window(&mut cmd);
    cmd
}

/// The installed Claude Code. On Windows only a real `claude.exe` counts (the SDK spawns a
/// non-`.js` path as a native binary, so npm's `claude` / `claude.cmd` shims would fail):
/// first any PATH entry, then the native installer's `%USERPROFILE%\.local\bin\claude.exe`.
/// `None` means the adapter's bundled CLI is used. Only locates it.
pub fn find_claude() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = Some(zeus_core::paths::home());
    find_claude_in(&path, home.as_deref())
}

/// Pure core of [`find_claude`]: `path` is a PATH-style list, `home` the user's home folder.
pub fn find_claude_in(path: &OsStr, home: Option<&Path>) -> Option<PathBuf> {
    #[cfg(windows)]
    const NAMES: &[&str] = &["claude.exe"];
    #[cfg(not(windows))]
    const NAMES: &[&str] = &["claude"];
    let on_path = std::env::split_paths(path).find_map(|d| NAMES.iter().map(|n| d.join(n)).find(|p| p.is_file()));
    on_path.or_else(|| {
        let p = home?.join(".local").join("bin").join(NAMES[0]);
        p.is_file().then_some(p)
    })
}

/// An installed Codex ACP agent (`codex-acp`) on PATH, and nothing else: ZeusCode never installs it.
pub fn find_codex_acp() -> Option<PathBuf> {
    find_codex_in(&std::env::var_os("PATH").unwrap_or_default())
}

/// Pure core of [`find_codex_acp`]: `path` is a PATH-style list.
pub fn find_codex_in(path: &OsStr) -> Option<PathBuf> {
    const NAMES: &[&str] = &["codex-acp.exe", "codex-acp"];
    std::env::split_paths(path).find_map(|d| NAMES.iter().map(|n| d.join(n)).find(|p| p.is_file()))
}

/// The command that runs Codex's ACP agent in `cwd` (same stdio rules as [`launch_command`]).
pub fn codex_command(bin: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    zeus_core::no_console_window(&mut cmd);
    cmd
}

/// The oldest Claude Code the app is happy with.
pub const MIN_CLAUDE_VERSION: &str = "2.1.300";

/// `"2.1.347 (Claude Code)"` -> `(2, 1, 347)`: the first `x.y.z` token of the output.
pub fn parse_claude_version(stdout: &str) -> Option<(u32, u32, u32)> {
    stdout.split_whitespace().find_map(parse_triple)
}

fn parse_triple(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.trim_start_matches('v').split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    it.next().is_none().then_some((a, b, c))
}

/// Runs `<claude> --version` (hidden console, 10 s timeout). Blocking: call it off the UI thread.
pub fn claude_version(claude: &Path) -> Option<(u32, u32, u32)> {
    let mut cmd = Command::new(claude);
    cmd.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    zeus_core::no_console_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        s
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    parse_claude_version(&reader.join().ok()?)
}

/// True when `v` is older than [`MIN_CLAUDE_VERSION`].
pub fn is_outdated(v: (u32, u32, u32)) -> bool {
    parse_triple(MIN_CLAUDE_VERSION).is_some_and(|min| v < min)
}

/// `version` of the installed adapter's `package.json`.
pub fn installed_adapter_version(tools: &Path) -> Option<String> {
    let text = std::fs::read_to_string(
        tools.join("node_modules").join(ADAPTER_SCOPE).join("claude-agent-acp").join("package.json"),
    )
    .ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v["version"].as_str().map(str::to_owned)
}

/// The adapter is installed but not at the version pinned in [`ADAPTER_PACKAGE`].
pub fn adapter_outdated(tools: &Path) -> bool {
    let pinned = ADAPTER_PACKAGE.rsplit('@').next().unwrap_or_default();
    installed_adapter_version(tools).is_some_and(|v| v != pinned)
}

/// The official one-line installer for Claude Code on this OS.
pub fn claude_install_line() -> &'static str {
    if cfg!(windows) {
        "irm https://claude.ai/install.ps1 | iex"
    } else {
        "curl -fsSL https://claude.ai/install.sh | bash"
    }
}

/// `node.exe` (or `node`) found on PATH.
pub fn find_node() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|d| ["node.exe", "node"].into_iter().map(|n| d.join(n)).find(|p| p.is_file()))
}
