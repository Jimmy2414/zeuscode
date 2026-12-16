//! Asks TypeScript which imports change when a folder moves (`workspace/willRenameFiles`, what VS
//! Code uses). It runs its own short-lived typescript-language-server in the project, off the UI
//! thread, so it works even when live errors for JS/TS are off.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use zeus_lsp::client::LspClient;
use zeus_lsp::document::{lsp_language_id, path_to_uri};

use crate::model::search::SKIP_DIRS;

/// A JS/TS file to open so the server loads the project: one inside `prefer`, else any in `root`.
fn any_script(prefer: &Path, root: &Path) -> Option<PathBuf> {
    let is_script = |p: &Path| matches!(p.extension().and_then(|e| e.to_str()), Some("ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts"));
    for dir in [prefer, root] {
        let walker = ignore::WalkBuilder::new(dir)
            .hidden(false)
            .require_git(false)
            .filter_entry(|e| !(e.file_type().is_some_and(|t| t.is_dir()) && SKIP_DIRS.iter().any(|d| e.file_name() == *d)))
            .build();
        if let Some(f) = walker.flatten().map(|e| e.into_path()).find(|p| p.is_file() && is_script(p)) {
            return Some(f);
        }
    }
    None
}

/// The `WorkspaceEdit` for moving `old` to `new` (`Value::Null` when nothing changes).
/// `Err` says why it could not be asked (no server, no JS/TS files, timeout, not supported).
pub fn ts_will_rename(server: &Path, root: &Path, old: &Path, new: &Path, timeout: Duration) -> Result<Value, String> {
    let open = any_script(old, root).ok_or_else(|| "no-scripts".to_string())?;
    let mut cmd = Command::new(server);
    cmd.arg("--stdio").current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    zeus_core::no_console_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    zeus_core::job::adopt(child.id());
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("no pipes".into());
    };
    let client = LspClient::start(stdout, stdin, |_, _| {});
    let root_uri = path_to_uri(root);
    let result = (|| {
        client.request_blocking(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "workspaceFolders": [{"uri": root_uri, "name": "project"}],
                "capabilities": {"workspace": {"fileOperations": {"willRename": true}, "workspaceEdit": {"documentChanges": true}}},
            }),
            timeout,
        )?;
        client.notify("initialized", json!({}))?;
        let text = std::fs::read_to_string(&open).map_err(|e| e.to_string())?;
        client.notify(
            "textDocument/didOpen",
            json!({"textDocument": {"uri": path_to_uri(&open), "languageId": lsp_language_id(&open).unwrap_or("typescript"), "version": 1, "text": text}}),
        )?;
        client.request_blocking("workspace/willRenameFiles", json!({"files": [{"oldUri": path_to_uri(old), "newUri": path_to_uri(new)}]}), timeout)
    })();
    let _ = client.request_blocking("shutdown", Value::Null, Duration::from_secs(2));
    let _ = client.notify("exit", Value::Null);
    zeus_core::kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
    result
}
