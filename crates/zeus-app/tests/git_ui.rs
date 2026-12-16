use zeus_app::ui::diff_view::{classify, DiffContent, MAX_DIFF_LINES};
use zeus_app::ui::git_panel::relative_time;
use zeus_git::{parse_diff, DiffKind, DiffLine};

#[test]
fn relative_time_in_spanish() {
    let now = 1_800_000_000u64;
    let ago = |s: u64| relative_time(&(now - s).to_string(), now);
    assert_eq!(ago(10), "recién");
    assert_eq!(ago(60), "hace 1 minuto");
    assert_eq!(ago(5 * 60), "hace 5 minutos");
    assert_eq!(ago(2 * 3600), "hace 2 horas");
    assert_eq!(ago(86_400), "hace 1 día");
    assert_eq!(ago(3 * 2_592_000), "hace 3 meses");
    assert_eq!(ago(2 * 31_536_000), "hace 2 años");
    assert_eq!(relative_time("ayer", now), "ayer");
}

#[test]
fn diff_content_kinds() {
    let text = parse_diff("@@ -1 +1 @@\n-a\n+b\n");
    assert_eq!(classify(&text), DiffContent::Lines);
    let bin = parse_diff("diff --git a/x.png b/x.png\nBinary files a/x.png and b/x.png differ\n");
    assert_eq!(classify(&bin), DiffContent::Binary);
    let big: Vec<DiffLine> = (0..=MAX_DIFF_LINES as u32)
        .map(|i| DiffLine { kind: DiffKind::Added, text: "x".into(), old_no: None, new_no: Some(i) })
        .collect();
    assert_eq!(classify(&big), DiffContent::TooBig);
    assert_eq!(classify(&parse_diff("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n")), DiffContent::Empty);
}
