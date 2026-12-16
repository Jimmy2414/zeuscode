//! Blocks of the big diff view (2-B Task 7).
use zeus_agent::diff::{DiffLine, LineKind};
use zeus_app::ui::big_diff::hunks;

fn l(k: LineKind) -> DiffLine {
    DiffLine { kind: k, text: String::new() }
}

#[test]
fn all_same_has_no_blocks() {
    assert!(hunks(&[l(LineKind::Same), l(LineKind::Same)]).is_empty());
}

#[test]
fn two_separate_changes_are_two_blocks() {
    use LineKind::*;
    let v = [l(Same), l(Added), l(Same), l(Same), l(Removed), l(Same)];
    assert_eq!(hunks(&v), vec![1..2, 4..5]);
}

#[test]
fn adjacent_added_and_removed_is_one_block() {
    use LineKind::*;
    let v = [l(Removed), l(Added), l(Added), l(Same)];
    assert_eq!(hunks(&v), vec![0..3]);
}

#[test]
fn change_at_the_end() {
    use LineKind::*;
    assert_eq!(hunks(&[l(Same), l(Added)]), vec![1..2]);
}
