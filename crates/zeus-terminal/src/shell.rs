use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The program the terminal runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub is_bash: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn bash(program: PathBuf) -> Shell {
    Shell { program, args: vec!["--login".into(), "-i".into()], is_bash: true }
}

/// `<Git>\bin\bash.exe` sets up the Git for Windows environment; `<Git>\usr\bin\bash.exe` doesn't.
#[cfg_attr(not(windows), allow(dead_code))]
fn bash_in(git_root: &Path) -> Option<PathBuf> {
    let b = git_root.join("bin").join("bash.exe");
    b.is_file().then_some(b)
}

/// Git Bash from the given Git install folders, then from the `git.exe` on `PATH`;
/// PowerShell when there's no Git.
pub fn find_shell(git_dirs: &[PathBuf], path_env: Option<&OsStr>) -> Shell {
    // macOS and Linux: the user's own shell (zsh on a Mac), as a login shell.
    #[cfg(not(windows))]
    {
        let _ = (git_dirs, path_env);
        let program = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
        let is_bash = program.ends_with("bash");
        Shell { program: PathBuf::from(program), args: vec!["-l".into()], is_bash }
    }
    #[cfg(windows)]
    {
        if let Some(b) = git_dirs.iter().find_map(|d| bash_in(d)) {
            return bash(b);
        }
        if let Some(path) = path_env {
            for dir in std::env::split_paths(path) {
                // <Git>\cmd\git.exe or <Git>\bin\git.exe → <Git>
                if dir.join("git.exe").is_file() {
                    if let Some(b) = dir.parent().and_then(bash_in) {
                        return bash(b);
                    }
                }
            }
        }
        Shell { program: PathBuf::from("powershell.exe"), args: vec!["-NoLogo".into()], is_bash: false }
    }
}
