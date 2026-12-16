//! The PR of a branch, read from `gh pr view --json …`, to show it next to the code.
use zeus_app::model::pr_detail::*;

const J: &str = r###"{"number":12,"title":"feat: agenda mobile (ABC-7)","body":"## Summary\n\n- [x] Hecho","state":"OPEN","isDraft":false,
"reviewDecision":"CHANGES_REQUESTED","headRefName":"fix/abc-7","baseRefName":"develop","url":"https://github.com/o/r/pull/12",
"author":{"login":"ana"},
"reviews":[{"author":{"login":"beto"},"state":"CHANGES_REQUESTED","body":"Falta el test"},{"author":{"login":"caro"},"state":"COMMENTED","body":""}],
"comments":[{"author":{"login":"bot"},"body":"Preview lista"}],
"statusCheckRollup":[{"__typename":"CheckRun","name":"test-e2e","status":"IN_PROGRESS","conclusion":null},{"__typename":"CheckRun","name":"checks","status":"COMPLETED","conclusion":"SUCCESS"},{"__typename":"StatusContext","context":"Deploy","state":"FAILURE"}],
"files":[{"path":"src/a.tsx","additions":10,"deletions":2}]}"###;

#[test]
fn reads_the_whole_pr() {
    let d = parse_pr_detail(J).unwrap();
    assert_eq!(d.info.number, 12);
    assert_eq!(d.info.label(), "PR #12 fix/abc-7 → develop · abierto · piden cambios");
    assert_eq!(d.author, "ana");
    assert_eq!(d.reviews, vec![("beto".to_string(), "✗ pidió cambios".to_string(), "Falta el test".to_string()), ("caro".to_string(), "💬 comentó".to_string(), String::new())]);
    assert_eq!(d.comments, vec![("bot".to_string(), "Preview lista".to_string())]);
    assert_eq!(d.checks, vec![("test-e2e".to_string(), Check::Running), ("checks".to_string(), Check::Ok), ("Deploy".to_string(), Check::Failed)]);
    assert_eq!(d.files, vec![("src/a.tsx".to_string(), 10, 2)]);
    assert_eq!(d.checks_summary(), "✓ 1 · ✗ 1 · ⏳ 1");
}

#[test]
fn no_pr_is_none() {
    assert!(parse_pr_detail("no pull requests found for branch \"x\"").is_none());
    assert!(parse_pr_detail("").is_none());
}
