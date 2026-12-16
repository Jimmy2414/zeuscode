//! ZeusCode core: running external tools, diagnostics and i18n.
mod diagnostic;
mod i18n;
pub mod paths;
pub mod log;
pub mod secret_store;
pub mod job;
mod runner;

pub use diagnostic::{Diagnostic, Severity};
pub use i18n::{t, tf, Lang};
pub use runner::{kill_tree, no_console_window, shell_command, CmdOutput, CommandRunner, FakeRunner, SystemRunner, ToolError};

/// Test helpers shared by the workspace crates.
pub mod testutil {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh directory under the system temp dir, removed on drop.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::SeqCst);
            let p = std::env::temp_dir().join(format!("zeus-test-{}-{n}", std::process::id())).join(name);
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
        }
    }
}
