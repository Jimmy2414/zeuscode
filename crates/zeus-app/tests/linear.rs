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

// Feedback: filters, the full card, existing branches and PRs.

const FULL: &str = r#"{"data":{"issues":{"nodes":[
 {"id":"i1","identifier":"DEV-4136","title":"Agenda en mobile","description":"Detalle del turno como panel.\n\n- Diálogos","branchName":"feature/dev-4136","url":"u","state":{"name":"In Review","type":"started"},
  "team":{"states":{"nodes":[{"id":"s"}]}},
  "attachments":{"nodes":[{"url":"https://github.com/org/repo/pull/1734","title":"Agenda mobile","sourceType":"github"},{"url":"https://figma.com/x","title":"Diseño","sourceType":"figma"}]}}
]}}}"#;

#[test]
fn full_issue_has_description_and_pr_links() {
    let v = parse_issues(FULL).unwrap();
    let i = &v[0];
    assert_eq!(i.description, "Detalle del turno como panel.\n\n- Diálogos");
    assert_eq!(i.prs, vec!["https://github.com/org/repo/pull/1734".to_string()]);
    assert_eq!(i.state, "In Review");
}

#[test]
fn query_filters_by_team_project_and_states() {
    let body: serde_json::Value = serde_json::from_str(&issues_query_for(Some("t1"), Some("p9"), false)).unwrap();
    let q = body["query"].as_str().unwrap();
    assert!(q.contains("\"t1\"") && q.contains("\"p9\""), "{q}");
    assert!(q.contains("backlog") && q.contains("isMe"), "{q}");
    let all: serde_json::Value = serde_json::from_str(&issues_query_for(None, None, true)).unwrap();
    assert!(!all["query"].as_str().unwrap().contains("team:"));
}

#[test]
fn review_states_are_hidden_unless_asked() {
    assert!(is_review_state("In Review"));
    assert!(is_review_state("Code review"));
    assert!(!is_review_state("In Progress"));
}

#[test]
fn branches_with_the_issue_key_are_found() {
    let b = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let found = branches_for_issue("DEV-4136", &b(&["develop", "fix/dev-4136", "feature/dev-41360"]), &b(&["origin/feature/dev-4136-agenda", "origin/develop"]));
    assert_eq!(found, vec!["fix/dev-4136".to_string(), "feature/dev-4136-agenda".to_string()]);
}

#[test]
fn teams_and_projects() {
    let j = r#"{"data":{"teams":{"nodes":[{"id":"t1","key":"DEV","name":"Desarrollo","projects":{"nodes":[{"id":"p1","name":"Agenda"}]}}]}}}"#;
    let t = parse_teams(j).unwrap();
    assert_eq!(t[0].key, "DEV");
    assert_eq!(t[0].projects, vec![("p1".to_string(), "Agenda".to_string())]);
}

#[test]
fn pr_status_from_gh() {
    let s = parse_pr_status(r#"{"number":1734,"state":"OPEN","isDraft":false,"reviewDecision":"APPROVED","baseRefName":"develop","headRefName":"fix/abc-1"}"#).unwrap();
    assert_eq!(s, "PR #1734 fix/abc-1 → develop · abierto · aprobado");
    let s = parse_pr_status(r#"{"number":5,"state":"MERGED","isDraft":false,"reviewDecision":"","baseRefName":"main"}"#).unwrap();
    assert_eq!(s, "PR #5 → main · mergeado");
}
