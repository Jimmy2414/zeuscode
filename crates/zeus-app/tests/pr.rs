//! 🔀 Crear PR and the CI badge.
use zeus_app::model::pr::*;

#[test]
fn issue_key_from_branch() {
    assert_eq!(issue_key("ABC-412-graficos"), Some("ABC-412".to_string()));
    assert_eq!(issue_key("feat/abc-88-login"), Some("ABC-88".to_string()));
    assert_eq!(issue_key("fix-map"), None);
    assert_eq!(issue_key("v2-cosas"), None, "one letter is not a team key");
}

#[test]
fn title_and_body_from_commits() {
    let commits = vec!["feat: gráficos a primitives".to_string(), "fix: leyenda".to_string()];
    assert_eq!(pr_title("ABC-412-graficos", &commits), "feat: gráficos a primitives");
    let body = pr_body(&commits, Some("ABC-412"));
    assert!(body.contains("- feat: gráficos a primitives\n- fix: leyenda"), "{body}");
    assert!(body.ends_with("Closes ABC-412\n"), "{body}");
    assert_eq!(pr_title("fix-map-scroll", &[]), "fix map scroll");
}

#[test]
fn ci_state_from_gh_json() {
    assert_eq!(parse_ci(r#"[{"status":"completed","conclusion":"success"}]"#), Some(Ci::Passed));
    assert_eq!(parse_ci(r#"[{"status":"completed","conclusion":"failure"}]"#), Some(Ci::Failed));
    assert_eq!(parse_ci(r#"[{"status":"in_progress","conclusion":""}]"#), Some(Ci::Running));
    assert_eq!(parse_ci("[]"), None);
}

#[test]
fn suggested_base_prefers_develop_then_main() {
    let b = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(suggested_base(&b(&["feat/x", "main", "develop"]), "feat/x"), Some("develop".to_string()));
    assert_eq!(suggested_base(&b(&["feat/x", "master"]), "feat/x"), Some("master".to_string()));
    assert_eq!(suggested_base(&b(&["feat/x", "otra"]), "feat/x"), Some("otra".to_string()), "any other branch");
    assert_eq!(suggested_base(&b(&["feat/x"]), "feat/x"), None);
}
