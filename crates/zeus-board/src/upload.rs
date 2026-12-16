use std::path::Path;
use zeus_core::CommandRunner;

use crate::{build_dir, compile, default_fqbn, BoardError, DetectedPort, ProjectPrefs};

const NANO: &str = "arduino:avr:nano";
const NANO_OLD: &str = "arduino:avr:nano:cpu=atmega328old";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadOutcome {
    Ok { fqbn: String },
    OkAfterOldBootloader,
}

fn run_upload(runner: &dyn CommandRunner, sketch_dir: &Path, port: &DetectedPort, fqbn: &str) -> Result<Result<(), String>, BoardError> {
    let args: Vec<String> = vec![
        "upload".into(),
        "-p".into(),
        port.address.clone(),
        "--fqbn".into(),
        fqbn.into(),
        "--input-dir".into(),
        build_dir(sketch_dir).to_string_lossy().into_owned(),
        sketch_dir.to_string_lossy().into_owned(),
    ];
    let out = runner.run("arduino-cli", &args, None)?;
    Ok(if out.status == 0 { Ok(()) } else { Err(out.stderr) })
}

fn is_sync_error(stderr: &str) -> bool {
    stderr.contains("not in sync") || stderr.contains("stk500_recv()")
}

/// Uploads an already compiled sketch. A Nano that fails to sync is retried with
/// the old bootloader (common on clones), and that choice is remembered for the project.
pub fn upload(runner: &dyn CommandRunner, sketch_dir: &Path, port: &DetectedPort, fqbn: &str) -> Result<UploadOutcome, BoardError> {
    let err = match run_upload(runner, sketch_dir, port, fqbn)? {
        Ok(()) => return Ok(UploadOutcome::Ok { fqbn: fqbn.to_string() }),
        Err(e) => e,
    };
    if fqbn != NANO || !is_sync_error(&err) {
        return Err(BoardError::Upload(err));
    }
    compile(runner, sketch_dir, NANO_OLD)?;
    run_upload(runner, sketch_dir, port, NANO_OLD)?.map_err(BoardError::Upload)?;
    let mut prefs = ProjectPrefs::load(sketch_dir);
    prefs.fqbn = Some(NANO_OLD.to_string());
    prefs.save(sketch_dir).map_err(|e| BoardError::Upload(e.to_string()))?;
    Ok(UploadOutcome::OkAfterOldBootloader)
}

/// The ▶ button: compile with the remembered or detected board, then upload.
pub fn compile_and_upload(runner: &dyn CommandRunner, sketch_dir: &Path, port: &DetectedPort) -> Result<UploadOutcome, BoardError> {
    let fqbn = ProjectPrefs::load(sketch_dir)
        .fqbn
        .or_else(|| default_fqbn(port))
        .ok_or_else(|| BoardError::UnknownBoard(port.address.clone()))?;
    compile(runner, sketch_dir, &fqbn)?;
    upload(runner, sketch_dir, port, &fqbn)
}
