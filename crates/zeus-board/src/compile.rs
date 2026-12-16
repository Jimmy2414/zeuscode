use std::path::{Path, PathBuf};
use zeus_core::CommandRunner;

use crate::{parse_gcc_errors, BoardError};

/// Where ZeusCode keeps build output for a sketch.
pub fn build_dir(sketch_dir: &Path) -> PathBuf {
    sketch_dir.join(".zeuscode").join("build")
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The main `.ino` file, which Arduino requires to be named like its folder.
pub fn check_sketch_layout(sketch_dir: &Path) -> Result<PathBuf, BoardError> {
    let canonical = sketch_dir.canonicalize().unwrap_or_else(|_| sketch_dir.to_path_buf());
    let folder = folder_name(&canonical);
    let main = sketch_dir.join(format!("{folder}.ino"));
    if main.is_file() {
        return Ok(main);
    }
    let ino = std::fs::read_dir(sketch_dir)
        .map_err(|e| BoardError::Parse(e.to_string()))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.to_lowercase().ends_with(".ino"))
        .unwrap_or_default();
    Err(BoardError::SketchNameMismatch { folder, ino })
}

fn run_compile(runner: &dyn CommandRunner, sketch_dir: &Path, fqbn: &str, extra: &[&str]) -> Result<(), BoardError> {
    check_sketch_layout(sketch_dir)?;
    let mut args: Vec<String> = vec!["compile".into(), "--fqbn".into(), fqbn.into()];
    args.extend(extra.iter().map(|s| s.to_string()));
    args.push("--build-path".into());
    args.push(build_dir(sketch_dir).to_string_lossy().into_owned());
    args.push(sketch_dir.to_string_lossy().into_owned());
    let out = runner.run("arduino-cli", &args, None)?;
    if out.status != 0 {
        let diagnostics = parse_gcc_errors(&out.stderr);
        if diagnostics.is_empty() {
            return Err(BoardError::CompileRaw(out.stderr.trim().to_string()));
        }
        return Err(BoardError::Compile(diagnostics));
    }
    Ok(())
}

pub fn compile(runner: &dyn CommandRunner, sketch_dir: &Path, fqbn: &str) -> Result<(), BoardError> {
    run_compile(runner, sketch_dir, fqbn, &[])
}

/// Writes `compile_commands.json` (for clangd) without building, and returns its path.
pub fn generate_compile_db(runner: &dyn CommandRunner, sketch_dir: &Path, fqbn: &str) -> Result<PathBuf, BoardError> {
    run_compile(runner, sketch_dir, fqbn, &["--only-compilation-database"])?;
    Ok(build_dir(sketch_dir).join("compile_commands.json"))
}
