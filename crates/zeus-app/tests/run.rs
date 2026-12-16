use std::path::{Path, PathBuf};
use zeus_app::model::files::ProjectKind;
use zeus_app::model::run::{compile_only_fqbn, compile_only_text, outcome_text, plan_run, RunGuard, RunPlan, RunState};
use zeus_board::{BoardError, DetectedPort, PortChoice, UploadOutcome};
use zeus_core::Lang;

fn port(addr: &str) -> DetectedPort {
    DetectedPort { address: addr.into(), vid: Some(0x1A86), pid: Some(0x7523), fqbn: None, board_name: None }
}

#[test]
fn sketch_with_one_board_uploads() {
    assert!(matches!(plan_run(ProjectKind::Sketch, PortChoice::One(port("COM6")), None, None), RunPlan::Upload { ref port } if port.address == "COM6"));
}

#[test]
fn sketch_with_two_boards_asks() {
    assert!(matches!(plan_run(ProjectKind::Sketch, PortChoice::Many(vec![port("COM3"), port("COM6")]), None, None), RunPlan::PickBoard(ref v) if v.len() == 2));
}

#[test]
fn sketch_without_board_still_compiles() {
    // A student without a board must still see compile errors.
    assert!(matches!(plan_run(ProjectKind::Sketch, PortChoice::None, None, None), RunPlan::CompileOnly));
}

#[test]
fn compile_only_uses_remembered_board_or_uno() {
    assert_eq!(compile_only_fqbn(Some("rp2040:rp2040:rpipico")), "rp2040:rp2040:rpipico");
    assert_eq!(compile_only_fqbn(None), "arduino:avr:uno");
}

#[test]
fn compile_only_success_asks_for_board() {
    assert_eq!(compile_only_text(&Ok(()), Lang::Es), RunState::Done("Compiló bien. Conectá la placa por USB para subirlo".into()));
}

#[test]
fn node_prefers_dev_script() {
    let pkg = r#"{"scripts":{"dev":"next dev","build":"next build"}}"#;
    match plan_run(ProjectKind::Node, PortChoice::None, Some(Path::new("src/app.ts")), Some(pkg)) {
        RunPlan::RunNode { script, file } => {
            assert_eq!(script.as_deref(), Some("dev"));
            assert_eq!(file, None);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn node_without_script_runs_active_ts() {
    match plan_run(ProjectKind::Node, PortChoice::None, Some(Path::new("src/app.ts")), Some("{}")) {
        RunPlan::RunNode { script, file } => {
            assert_eq!(script, None);
            assert_eq!(file, Some(PathBuf::from("src/app.ts")));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn other_project_with_markdown_does_nothing() {
    assert!(matches!(plan_run(ProjectKind::Other, PortChoice::None, Some(Path::new("README.md")), None), RunPlan::Nothing));
}

#[test]
fn guard_blocks_second_run() {
    let mut g = RunGuard::default();
    assert!(g.try_start());
    assert!(!g.try_start());
    g.finish();
    assert!(g.try_start());
}

#[test]
fn outcome_texts() {
    assert_eq!(outcome_text(&Ok(UploadOutcome::OkAfterOldBootloader), Lang::Es), RunState::Done("¡Listo! (tu placa usa el bootloader viejo: lo recordé para este proyecto)".into()));
    assert_eq!(outcome_text(&Ok(UploadOutcome::Ok { fqbn: "arduino:avr:uno".into() }), Lang::Es), RunState::Done("¡Listo! El programa ya corre en la placa".into()));
    let e: Result<UploadOutcome, BoardError> = Err(BoardError::UnknownBoard("COM8".into()));
    assert_eq!(outcome_text(&e, Lang::Es), RunState::Failed("No reconozco la placa en COM8: elegila a mano".into()));
}

#[test]
fn stopping_kills_the_whole_process_tree() {
    // `cmd /C npm run dev` → killing cmd alone leaves node running.
    assert_eq!(zeus_app::model::run::kill_tree_args(4242), vec!["/PID", "4242", "/T", "/F"]);
}
