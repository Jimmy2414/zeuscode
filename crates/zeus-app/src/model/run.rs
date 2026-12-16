use std::path::{Path, PathBuf};
use zeus_board::{BoardError, DetectedPort, PortChoice, UploadOutcome};
use zeus_core::{t, Lang};
use zeus_lsp::{language_for, LanguageId};

use super::files::ProjectKind;

/// What the ▶ area of the status bar shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    Idle,
    Compiling,
    Uploading,
    Done(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunPlan {
    Upload { port: DetectedPort },
    PickBoard(Vec<DetectedPort>),
    NoBoard,
    /// No board connected: compile anyway so the errors show up.
    CompileOnly,
    /// `npm run <script>`, or `node`/`npx tsx` on the file.
    RunNode { script: Option<String>, file: Option<PathBuf> },
    Nothing,
}

fn has_script(package_json: &str, name: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(package_json)
        .ok()
        .and_then(|v| v.get("scripts")?.get(name).cloned())
        .is_some()
}

/// Decides what ▶ does for this project.
pub fn plan_run(kind: ProjectKind, choice: PortChoice, active_file: Option<&Path>, package_json: Option<&str>) -> RunPlan {
    match kind {
        ProjectKind::Sketch => match choice {
            PortChoice::One(port) => RunPlan::Upload { port },
            PortChoice::Many(v) => RunPlan::PickBoard(v),
            PortChoice::None => RunPlan::CompileOnly,
        },
        ProjectKind::Node | ProjectKind::Other => {
            if package_json.is_some_and(|p| has_script(p, "dev")) {
                return RunPlan::RunNode { script: Some("dev".into()), file: None };
            }
            match active_file {
                Some(f) if matches!(language_for(f), Some(LanguageId::JavaScript | LanguageId::TypeScript)) => {
                    RunPlan::RunNode { script: None, file: Some(f.to_path_buf()) }
                }
                _ => RunPlan::Nothing,
            }
        }
    }
}

/// Only one compile/upload at a time.
#[derive(Debug, Default)]
pub struct RunGuard {
    busy: bool,
}

impl RunGuard {
    pub fn try_start(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        true
    }

    pub fn finish(&mut self) {
        self.busy = false;
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }
}

pub fn outcome_text(r: &Result<UploadOutcome, BoardError>, lang: Lang) -> RunState {
    match r {
        Ok(UploadOutcome::Ok { .. }) => RunState::Done(t(lang, "upload.ok")),
        Ok(UploadOutcome::OkAfterOldBootloader) => RunState::Done(t(lang, "upload.ok_old_bootloader")),
        Err(e) => RunState::Failed(e.message(lang)),
    }
}

/// Board used to compile with nothing plugged in: the project's remembered one, else an Uno.
pub fn compile_only_fqbn(remembered: Option<&str>) -> String {
    remembered.unwrap_or("arduino:avr:uno").to_string()
}

pub fn compile_only_text(r: &Result<(), BoardError>, lang: Lang) -> RunState {
    match r {
        Ok(()) => RunState::Done(t(lang, "run.compiled_no_board")),
        Err(e) => RunState::Failed(e.message(lang)),
    }
}

/// `taskkill` arguments that stop a process and all its children.
pub fn kill_tree_args(pid: u32) -> Vec<String> {
    vec!["/PID".into(), pid.to_string(), "/T".into(), "/F".into()]
}
