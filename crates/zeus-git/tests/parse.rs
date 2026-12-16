use zeus_git::{explain, parse_diff, parse_log, parse_status_v2, DiffKind, GitProblem};

#[test]
fn status_reads_upstream_and_unborn() {
    let st = parse_status_v2("# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0");
    assert_eq!(st.upstream.as_deref(), Some("origin/main"));
    assert!(!st.unborn);
    assert_eq!((st.ahead, st.behind), (2, 1));
    let st = parse_status_v2("# branch.oid (initial)\0# branch.head main\0? a.txt\0");
    assert!(st.unborn);
    assert_eq!(st.upstream, None);
}

#[test]
fn log_splits_on_separators() {
    let raw = "a1b2c3d\x1fJuan\x1f2 hours ago\x1ffix: a | b ñandú\x1e\ne4f5a6b\x1fAna\x1f3 days ago\x1fprimero\x1e\n";
    let log = parse_log(raw);
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].hash, "a1b2c3d");
    assert_eq!(log[0].author, "Juan");
    assert_eq!(log[0].when, "2 hours ago");
    assert_eq!(log[0].subject, "fix: a | b ñandú");
    assert_eq!(log[1].subject, "primero");
    assert!(parse_log("").is_empty());
}

#[test]
fn diff_numbers_lines() {
    let raw = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -3,2 +3,3 @@ fn f\n uno\n-dos\n+DOS\n+tres\n\\ No newline at end of file\n";
    let d = parse_diff(raw);
    let kinds: Vec<DiffKind> = d.iter().map(|l| l.kind).collect();
    use DiffKind::*;
    assert_eq!(kinds, vec![Meta, Meta, Meta, Meta, Hunk, Context, Removed, Added, Added, Meta]);
    assert_eq!((d[5].old_no, d[5].new_no), (Some(3), Some(3)));
    assert_eq!(d[5].text, "uno");
    assert_eq!((d[6].old_no, d[6].new_no), (Some(4), None));
    assert_eq!((d[7].old_no, d[7].new_no), (None, Some(4)));
    assert_eq!((d[8].old_no, d[8].new_no), (None, Some(5)));
    assert_eq!(d[8].text, "tres");
}

#[test]
fn explain_known_errors() {
    use GitProblem::*;
    let cases = [
        ("fatal: The current branch feature has no upstream branch.\nTo push the current branch...", NoUpstream),
        ("Author identity unknown\n\n*** Please tell me who you are.", NeedsIdentity),
        ("fatal: unable to access 'https://x/': Could not resolve host: x", Offline),
        ("remote: Invalid username or password.\nfatal: Authentication failed for 'https://x/'", AuthFailed),
        ("fatal: could not read Username for 'https://github.com': terminal prompts disabled", AuthFailed),
        ("hint: Diverging branches can't be fast-forwarded\nfatal: Not possible to fast-forward, aborting.", PullConflict),
        (" ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs", Rejected),
        ("fatal: not a git repository (or any of the parent directories): .git", NotARepo),
        ("On branch main\nnothing to commit, working tree clean", NothingToCommit),
    ];
    for (stderr, want) in cases {
        assert_eq!(explain(stderr), Some(want), "{stderr}");
    }
    assert_eq!(explain("something else entirely"), None);
}

#[test]
fn origin_missing_is_no_upstream() {
    assert_eq!(
        zeus_git::explain("fatal: 'origin' does not appear to be a git repository\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights"),
        Some(zeus_git::GitProblem::NoUpstream)
    );
    assert_eq!(zeus_git::explain("error: No such remote 'origin'"), Some(zeus_git::GitProblem::NoUpstream));
}

#[test]
fn numstat_counts_and_binary() {
    let f = zeus_git::parse_numstat("3\t1\ta.rs\0-\t-\timg.png\0");
    assert_eq!(f.len(), 2);
    assert_eq!((f[0].path.as_str(), f[0].added, f[0].removed), ("a.rs", 3, 1));
    assert_eq!((f[1].path.as_str(), f[1].added, f[1].removed), ("img.png", 0, 0));
}

#[test]
fn numstat_rename_uses_new_path() {
    let mut f = zeus_git::parse_numstat("2\t0\t\0viejo.rs\0nuevo ñ.rs\0");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].path, "nuevo ñ.rs");
    zeus_git::apply_name_status(&mut f, "R100\0viejo.rs\0nuevo ñ.rs\0");
    assert_eq!(f[0].status, 'R');
}

#[test]
fn name_status_marks_added_and_deleted() {
    let mut f = zeus_git::parse_numstat(concat!("5\t0\tnuevo.rs\0", "0\t4\tborrado.rs\0"));
    zeus_git::apply_name_status(&mut f, "A\0nuevo.rs\0D\0borrado.rs\0");
    assert_eq!((f[0].status, f[1].status), ('A', 'D'));
}

#[test]
fn rename_keeps_old_path() {
    let mut files = zeus_git::parse_numstat("1\t0\t\0old/a.ts\0new/a.ts\0");
    zeus_git::apply_name_status(&mut files, "R100\0old/a.ts\0new/a.ts\0");
    assert_eq!(files[0].path, "new/a.ts");
    assert_eq!(files[0].old_path.as_deref(), Some("old/a.ts"));
    assert_eq!(files[0].status, 'R');
}
