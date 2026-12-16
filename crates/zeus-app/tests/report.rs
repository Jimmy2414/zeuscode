//! "Reportar un problema": a GitHub issue already filled in.
use zeus_app::model::report::*;

#[test]
fn bug_url_carries_version_os_and_log() {
    let u = bug_report_url("0.2.0", "Windows 11", &["[1] ZeusCode 0.2.0 arrancó".into(), "[2] PANIC: algo".into()]);
    assert!(u.starts_with("https://github.com/Jimmy2414/zeuscode/issues/new?"));
    assert!(u.contains("template=bug.yml"));
    assert!(u.contains("0.2.0"));
    assert!(u.contains("PANIC%3A%20algo"), "{u}");
    assert!(!u.contains(' '), "encoded");
}

#[test]
fn long_logs_are_cut_to_fit_a_url() {
    let lines: Vec<String> = (0..2000).map(|i| format!("[{i}] una línea larga de log para llenar")).collect();
    assert!(bug_report_url("0.2.0", "Windows", &lines).len() < 7000);
}

#[test]
fn idea_url_opens_the_idea_template() {
    assert!(idea_url().contains("template=idea.yml"));
}
