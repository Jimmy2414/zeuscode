//! 🎫 Linear: my open issues, and "Empezar" (branch + In progress).
use zeus_app::model::linear::*;

const JSON: &str = r#"{"data":{"viewer":{"assignedIssues":{"nodes":[
 {"id":"a1","identifier":"ABC-412","title":"Gráficos a primitives","branchName":"juan/abc-412-graficos-a-primitives","url":"https://linear.app/x/issue/ABC-412","state":{"name":"Todo","type":"unstarted"},"team":{"states":{"nodes":[{"id":"s-started"}]}}},
 {"id":"a2","identifier":"ABC-88","title":"Login","branchName":"","url":"u","state":{"name":"In Progress","type":"started"},"team":{"states":{"nodes":[]}}}
]}}}}"#;

#[test]
fn parses_my_issues() {
    let v = parse_issues(JSON).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].identifier, "ABC-412");
    assert_eq!(v[0].branch, "juan/abc-412-graficos-a-primitives");
    assert_eq!(v[0].started_state.as_deref(), Some("s-started"));
    assert!(!v[0].started);
    assert!(v[1].started);
    assert_eq!(v[1].branch, "abc-88-login", "a branch name is made when Linear gives none");
}

#[test]
fn errors_come_back_readable() {
    assert_eq!(parse_issues(r#"{"errors":[{"message":"Authentication required"}]}"#), Err("Authentication required".to_string()));
}

#[test]
fn start_mutation_names_issue_and_state() {
    let body: serde_json::Value = serde_json::from_str(&start_mutation("a1", "s-started")).unwrap();
    let m = body["query"].as_str().unwrap();
    assert!(m.contains("issueUpdate"));
    assert!(m.contains("\"a1\"") && m.contains("\"s-started\""));
}
