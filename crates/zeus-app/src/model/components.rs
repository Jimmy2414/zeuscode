//! The tools ZeusCode can download when they are missing (Node.js, Git with Bash, arduino-cli) and
//! Claude Code, which keeps its official installer. Versions and SHA-256 are pinned: a download is
//! used only if its hash matches.
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    Node,
    Git,
    Arduino,
    Claude,
}

impl Component {
    pub const ALL: [Component; 4] = [Component::Node, Component::Git, Component::Arduino, Component::Claude];

    /// The name in `--components` and in the installer.
    pub fn id(self) -> &'static str {
        match self {
            Component::Node => "node",
            Component::Git => "git",
            Component::Arduino => "arduino",
            Component::Claude => "claude",
        }
    }

    pub fn from_id(id: &str) -> Option<Component> {
        Component::ALL.into_iter().find(|c| c.id() == id.trim())
    }
}

/// An official download with its expected SHA-256 (lowercase hex).
#[derive(Clone, Copy, Debug)]
pub struct Pinned {
    pub url: &'static str,
    pub sha256: &'static str,
    pub file: &'static str,
}

/// Checked against the official pages on 2026-12-15. Changing a version = changing its line.
pub fn pinned(c: Component) -> Option<Pinned> {
    match c {
        Component::Node => Some(Pinned {
            url: "https://nodejs.org/dist/v26.15.0/node-v26.15.0-win-x64.zip",
            sha256: "879421a4c4fc4c77a55c8e12ac1e1dadb3c4d4a52292d89d86a853468ba97f53",
            file: "node-v26.15.0-win-x64.zip",
        }),
        Component::Git => Some(Pinned {
            url: "https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/PortableGit-2.56.1.2-64-bit.7z.exe",
            sha256: "61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391",
            file: "PortableGit-2.56.1.2-64-bit.7z.exe",
        }),
        Component::Arduino => Some(Pinned {
            url: "https://github.com/arduino/arduino-cli/releases/download/v1.6.0/arduino-cli_1.6.0_Windows_64bit.zip",
            sha256: "2769b9b282ce597db9679d8ec14d726d57004ca4205ef4d7a795bf36b6cdc9d8",
            file: "arduino-cli_1.6.0_Windows_64bit.zip",
        }),
        Component::Claude => None,
    }
}

pub fn exe_name(c: Component) -> &'static str {
    match c {
        Component::Node => "node.exe",
        Component::Git => "git.exe",
        Component::Arduino => "arduino-cli.exe",
        Component::Claude => "claude.exe",
    }
}

/// `%LOCALAPPDATA%\ZeusCode\tools`: where downloaded tools live (arduino-cli.exe directly in it).
pub fn tools_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ZeusCode").join("tools")
}

/// The folders of `tools` that go in ZeusCode's PATH.
pub fn path_dirs(tools: &Path) -> Vec<PathBuf> {
    vec![
        tools.to_path_buf(),
        tools.join("node"),
        tools.join("git").join("cmd"),
        tools.join("git").join("bin"),
        tools.join("git").join("usr").join("bin"),
    ]
}

/// `current` with the missing `dirs` added at the end: the user's own tools keep winning.
pub fn with_tools_path(current: &str, dirs: &[PathBuf]) -> String {
    let norm = |s: &str| s.trim().trim_end_matches('\\').to_lowercase();
    let mut out: Vec<String> = current.split(';').filter(|s| !s.trim().is_empty()).map(str::to_string).collect();
    for d in dirs {
        let d = d.to_string_lossy().to_string();
        if !out.iter().any(|e| norm(e) == norm(&d)) {
            out.push(d);
        }
    }
    out.join(";")
}

/// `--components node,git,…` (from the installer). `None` when the argument is not there.
pub fn parse_components_arg(args: &[String]) -> Option<Vec<Component>> {
    let i = args.iter().position(|a| a == "--components")?;
    let mut list = Vec::new();
    for c in args.get(i + 1).map(String::as_str).unwrap_or("").split(',').filter_map(Component::from_id) {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    Some(list)
}

/// Whether the file's SHA-256 is `hex` (any case).
pub fn sha256_matches(path: &Path, hex: &str) -> std::io::Result<bool> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(got.eq_ignore_ascii_case(hex.trim()))
}

/// Where a component is: first the user's own PATH (`path_var`), then ZeusCode's `tools`.
/// Claude Code is also looked for where its official installer puts it.
pub fn detect(c: Component, path_var: &str, tools: &Path) -> Option<PathBuf> {
    let exe = exe_name(c);
    let on = |dirs: Vec<PathBuf>| dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file());
    let user: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    on(user).or_else(|| on(path_dirs(tools))).or_else(|| match c {
        Component::Claude => {
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
            zeus_agent::setup::find_claude_in(std::ffi::OsStr::new(path_var), home.as_deref())
        }
        Component::Git => Some(PathBuf::from(r"C:\Program Files\Git\cmd\git.exe")).filter(|p| p.is_file()),
        _ => None,
    })
}
