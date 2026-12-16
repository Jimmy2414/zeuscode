//! 2-D: the bug flow.
use zeus_app::model::bugflow::*;

#[test]
fn snippet_is_numbered_and_marks_the_line() {
    let text = "a\nb\nc\nd\ne\n";
    assert_eq!(snippet(text, 3, 1), "   2 | b\n>  3 | c\n   4 | d");
    assert_eq!(snippet(text, 1, 1), ">  1 | a\n   2 | b");
}

#[test]
fn prompt_has_error_place_and_the_format() {
    let p = bug_prompt("src/a.ts", 12, Some("Type 'string' is not assignable to type 'number'."), ">  12 | x = 'hola'");
    assert!(p.contains("src/a.ts:12"));
    assert!(p.contains("Type 'string' is not assignable"));
    assert!(p.contains("## Por qué falla"));
    assert!(p.contains("**Opción A"));
    assert!(p.contains("Esperá"));
    let q = bug_prompt("main.ino", 3, None, ">   3 | x");
    assert!(q.contains("no hace lo que espero"), "{q}");
}

#[test]
fn why_summary_is_the_first_sentence() {
    let a = "## Por qué falla\n`total` es un string porque viene del input. Por eso la suma concatena.\n\n## Opciones\n**Opción A — Number()**";
    assert_eq!(why_summary(a), Some("`total` es un string porque viene del input.".to_string()));
    assert_eq!(why_summary("sin secciones"), None);
    let long = format!("## Por qué falla\n{}", "x".repeat(300));
    assert!(why_summary(&long).unwrap().chars().count() <= 120);
}
