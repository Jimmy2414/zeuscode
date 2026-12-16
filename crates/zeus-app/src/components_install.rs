//! Downloads a pinned component with Windows' own `curl.exe`, checks its SHA-256 and unpacks it
//! into ZeusCode's `tools` folder. Blocking: call it from a background thread.
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::model::components::{pinned, sha256_matches, Component};

fn quiet(mut cmd: Command) -> Command {
    zeus_core::no_console_window(&mut cmd);
    cmd
}

fn run(cmd: Command, what: &str) -> Result<(), String> {
    let mut cmd = quiet(cmd);
    let out = cmd.output().map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{what}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Downloads, verifies and unpacks `c` into `tools`. `progress` gets the bytes downloaded so far.
/// On any error or cancel nothing is left half-done in `tools`.
pub fn download_and_unpack(c: Component, tools: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<(), String> {
    let p = pinned(c).ok_or("no download for this component")?;
    std::fs::create_dir_all(tools).map_err(|e| e.to_string())?;
    let tmp_dir = tools.join(format!(".tmp-{}", c.id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let file = tmp_dir.join(p.file);
        // 1. Download, polling the size for the progress and the cancel flag.
        let mut curl = Command::new("curl.exe");
        curl.args(["-L", "--fail", "-sS", "-o"]).arg(&file).arg(p.url);
        let mut child = quiet(curl).spawn().map_err(|e| format!("curl: {e}"))?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("cancelled".to_string());
            }
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err(format!("curl exit {status}"));
                }
                break;
            }
            progress(std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0));
            std::thread::sleep(Duration::from_millis(250));
        }
        // 2. Verify.
        if !sha256_matches(&file, p.sha256).map_err(|e| e.to_string())? {
            return Err("hash".to_string());
        }
        // 3. Unpack into the temp folder, then move into place.
        let out = tmp_dir.join("out");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        match c {
            Component::Git => {
                let mut x = Command::new(&file);
                x.arg("-y").arg(format!("-o{}", out.display()));
                run(x, "PortableGit")?;
                replace_dir(&out, &tools.join("git"))
            }
            Component::Node => {
                let mut x = Command::new("tar.exe");
                x.arg("-xf").arg(&file).arg("-C").arg(&out);
                run(x, "tar")?;
                let inner = std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.is_dir()).ok_or("node zip without folder")?;
                replace_dir(&inner, &tools.join("node"))
            }
            Component::Arduino => {
                let mut x = Command::new("tar.exe");
                x.arg("-xf").arg(&file).arg("-C").arg(&out);
                run(x, "tar")?;
                let dest = tools.join("arduino-cli.exe");
                let _ = std::fs::remove_file(&dest);
                std::fs::rename(out.join("arduino-cli.exe"), dest).map_err(|e| e.to_string())
            }
            Component::Claude => Err("Claude Code uses its official installer".to_string()),
        }
    })();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Puts `from` at `to`, replacing an older copy.
fn replace_dir(from: &Path, to: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(to);
    std::fs::rename(from, to).map_err(|e| e.to_string())
}
