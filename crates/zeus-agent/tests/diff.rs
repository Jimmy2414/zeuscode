use zeus_agent::diff::{compact, diff_lines, DiffLine, LineKind};

#[test]
fn diff_marks_removed_and_added() {
    let d = diff_lines(Some("a\nb\nc\n"), "a\nB\nc\n");
    let kinds: Vec<_> = d.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, [LineKind::Same, LineKind::Removed, LineKind::Added, LineKind::Same]);
    let texts: Vec<_> = d.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["a", "b", "B", "c"]);
}

#[test]
fn new_file_is_all_added() {
    let d = diff_lines(None, "x\ny\n");
    assert_eq!(d.len(), 2);
    assert!(d.iter().all(|l| l.kind == LineKind::Added));
}

#[test]
fn compact_hides_far_unchanged_lines() {
    let same = |i: usize| DiffLine { kind: LineKind::Same, text: format!("s{i}") };
    let mut v: Vec<DiffLine> = (0..20).map(same).collect();
    v.push(DiffLine { kind: LineKind::Removed, text: "r".into() });
    v.extend((20..40).map(same));
    let c = compact(&v, 2);
    assert_eq!(c.len(), 2 + 1 + 2 + 2);
    assert!(c[0].is_none());
    assert!(c.last().unwrap().is_none());
    assert_eq!(c.iter().filter(|x| x.is_some()).count(), 5);
}
