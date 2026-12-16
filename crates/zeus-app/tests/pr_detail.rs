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

#[test]
fn git_label_says_the_state_in_words() {
    let d = parse_pr_detail(J).unwrap();
    assert_eq!(git_label(&d.info), "🔀 PR abierto · piden cambios");
    let mut i = d.info.clone();
    i.review = String::new();
    assert_eq!(git_label(&i), "🔀 PR abierto");
    i.draft = true;
    assert_eq!(git_label(&i), "🔀 PR borrador");
    i.state = "MERGED".into();
    assert_eq!(git_label(&i), "🔀 PR mergeado");
}

#[test]
fn inline_comments_from_the_api() {
    let j = r#"[{"user":{"login":"beto"},"body":"Esto rompe en mobile","path":"src/a.tsx","line":12,"original_line":10},{"user":{"login":"caro"},"body":"ok","path":"src/b.ts","line":null,"original_line":7}]"#;
    let v = parse_inline_comments(j);
    assert_eq!(v, vec![("beto".to_string(), "src/a.tsx:12".to_string(), "Esto rompe en mobile".to_string()), ("caro".to_string(), "src/b.ts:7".to_string(), "ok".to_string())]);
}

#[test]
fn comment_count_and_messages() {
    let mut d = parse_pr_detail(J).unwrap();
    d.inline = parse_inline_comments(r#"[{"user":{"login":"beto"},"body":"x","path":"a","line":1}]"#);
    assert_eq!(d.comment_count(), 3, "1 comment + 1 review with text + 1 inline; empty reviews do not count");
    let m = review_request_message(&d);
    assert!(m.contains("#12") && m.contains("feat: agenda mobile (ABC-7)") && m.contains("fix/abc-7 → develop") && m.contains("https://github.com/o/r/pull/12"), "{m}");
    let p = resolve_comments_prompt(&d);
    assert!(p.contains("#12") && p.contains("gh pr view 12 --comments") && p.contains("pulls/12/comments"), "{p}");
    assert!(p.contains("push"), "asks before pushing: {p}");
}

#[test]
fn bot_comments_are_left_out() {
    let j = r###"{"number":5,"title":"t","state":"OPEN","isDraft":false,"reviewDecision":"","headRefName":"h","baseRefName":"b","url":"u","author":{"login":"ana"},"reviews":[],
    "comments":[{"author":{"login":"vercel"},"body":"[vc]: #abc"},{"author":{"login":"linear"},"body":"<!-- linear-linkback -->"},{"author":{"login":"github-actions"},"body":"x"},{"author":{"login":"renovate[bot]"},"body":"y"},{"author":{"login":"beto"},"body":"<details>Mirá <b>esto</b></details>"}],
    "statusCheckRollup":[],"files":[]}"###;
    let d = parse_pr_detail(j).unwrap();
    assert_eq!(d.comments, vec![("beto".to_string(), "Mirá esto".to_string())]);
    let inline = parse_inline_comments(r#"[{"user":{"login":"coderabbitai[bot]","type":"Bot"},"body":"x","path":"a","line":1}]"#);
    assert!(inline.is_empty());
}
