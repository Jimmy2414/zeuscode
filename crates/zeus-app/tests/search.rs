use std::sync::atomic::AtomicBool;
use zeus_app::model::search::{query_error, build_matcher, search, SearchOpts, MAX_HITS};
use zeus_core::testutil::TempDir;

fn opts() -> SearchOpts {
    SearchOpts { case: false, word: false, regex: false }
}

fn write(t: &TempDir, rel: &str, text: &str) {
    let p = t.path().join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

#[test]
fn finds_with_line_numbers() {
    let t = TempDir::new("s1");
    write(&t, "src/a.ts", "uno\nconst foo = 1;\ntres foo\n");
    let (hits, truncated) = search(t.path(), "foo", opts(), &AtomicBool::new(false));
    assert!(!truncated);
    assert_eq!(hits.iter().map(|h| h.line).collect::<Vec<_>>(), vec![2, 3]);
    assert_eq!(hits[0].text, "const foo = 1;");
    assert_eq!(hits[0].ranges, vec![6..9]);
    assert!(hits[0].path.ends_with("src/a.ts") || hits[0].path.ends_with("src\\a.ts"));
}

#[test]
fn case_and_word_options() {
    let t = TempDir::new("s2");
    write(&t, "a.txt", "foo\nFoo\nfood\n");
    let n = |o: SearchOpts, q: &str| search(t.path(), q, o, &AtomicBool::new(false)).0.len();
    assert_eq!(n(opts(), "foo"), 3);
    assert_eq!(n(SearchOpts { case: true, ..opts() }, "Foo"), 1);
    assert_eq!(n(SearchOpts { word: true, ..opts() }, "foo"), 2);
}

#[test]
fn regex_option() {
    let t = TempDir::new("s3");
    write(&t, "a.txt", "x1\nxy\nx22\n");
    let (hits, _) = search(t.path(), r"x\d+", SearchOpts { regex: true, ..opts() }, &AtomicBool::new(false));
    assert_eq!(hits.len(), 2);
    // without regex the same text is literal
    assert_eq!(search(t.path(), r"x\d+", opts(), &AtomicBool::new(false)).0.len(), 0);
}

#[test]
fn bad_regex_is_error() {
    assert!(build_matcher("(", SearchOpts { regex: true, ..opts() }).is_err());
    assert!(build_matcher("(", opts()).is_ok());
}

#[test]
fn respects_gitignore_and_skip_dirs() {
    let t = TempDir::new("s4");
    write(&t, ".gitignore", "secret.txt\n");
    write(&t, "secret.txt", "aguja\n");
    write(&t, "node_modules/x/a.js", "aguja\n");
    write(&t, ".next/a.js", "aguja\n");
    write(&t, "src/ok.js", "aguja\n");
    let (hits, _) = search(t.path(), "aguja", opts(), &AtomicBool::new(false));
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!(hits[0].path.to_string_lossy().contains("ok.js"));
}

#[test]
fn skips_binary_and_big_files() {
    let t = TempDir::new("s5");
    write(&t, "bin.dat", "aguja\0\0\0");
    write(&t, "big.min.js", &format!("aguja{}", "x".repeat(1_100_000)));
    write(&t, "ok.txt", "aguja");
    let (hits, _) = search(t.path(), "aguja", opts(), &AtomicBool::new(false));
    assert_eq!(hits.len(), 1, "{hits:?}");
}

#[test]
fn long_lines_are_trimmed() {
    let t = TempDir::new("s5b");
    write(&t, "a.txt", &format!("{}aguja{}", "a".repeat(50), "b".repeat(1000)));
    let (hits, _) = search(t.path(), "aguja", opts(), &AtomicBool::new(false));
    assert!(hits[0].text.chars().count() <= 300);
    let r = hits[0].ranges[0].clone();
    assert_eq!(&hits[0].text[r], "aguja");
}

#[test]
fn truncates_at_max() {
    let t = TempDir::new("s6");
    write(&t, "a.txt", &"aguja\n".repeat(MAX_HITS + 1));
    let (hits, truncated) = search(t.path(), "aguja", opts(), &AtomicBool::new(false));
    assert_eq!(hits.len(), MAX_HITS);
    assert!(truncated);
}

#[test]
fn cancel_stops_early() {
    let t = TempDir::new("s7");
    write(&t, "a.txt", "aguja\n");
    let (hits, _) = search(t.path(), "aguja", opts(), &AtomicBool::new(true));
    assert!(hits.is_empty());
}

#[test]
fn empty_query_finds_nothing() {
    let t = TempDir::new("s8");
    write(&t, "a.txt", "aguja\n");
    assert!(search(t.path(), "", opts(), &AtomicBool::new(false)).0.is_empty());
}

#[test]
fn bad_regex_gives_a_one_line_error() {
    let re = SearchOpts { regex: true, ..SearchOpts::default() };
    let e = query_error("(abc", re).expect("unclosed group is an error");
    assert!(!e.is_empty() && !e.contains('\n'), "{e:?}");
    assert_eq!(query_error("(abc", SearchOpts::default()), None, "plain text is escaped");
    assert_eq!(query_error("a.c", re), None);
}

#[test]
fn search_skips_worktrees() {
    let t = TempDir::new("s-wt");
    write(&t, ".claude/worktrees/w1/a.ts", "foo\n");
    write(&t, "src/a.ts", "foo\n");
    let (hits, _) = search(t.path(), "foo", opts(), &AtomicBool::new(false));
    assert_eq!(hits.len(), 1, "{hits:?}");
}
