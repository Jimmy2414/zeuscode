use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zeus_lsp::document::{
    char_col_to_utf16, lsp_language_id, path_to_uri, uri_to_path, utf16_to_char_col, ChangeBatcher, OpenDocs,
};

#[test]
fn uri_roundtrip_with_spaces_and_enie() {
    let p = Path::new(r"C:\Mis Cosas\a ñ.ino");
    let uri = path_to_uri(p);
    assert_eq!(uri, "file:///C:/Mis%20Cosas/a%20%C3%B1.ino");
    assert_eq!(uri_to_path(&uri), Some(PathBuf::from(r"C:\Mis Cosas\a ñ.ino")));
}

#[test]
fn parses_clangd_style_encoded_drive() {
    assert_eq!(uri_to_path("file:///c%3A/x/blink.ino"), Some(PathBuf::from(r"c:\x\blink.ino")));
    assert_eq!(uri_to_path("http://x"), None);
}

#[test]
fn utf16_with_emoji_and_enie() {
    let line = "ñ😀x";
    assert_eq!(char_col_to_utf16(line, 2), 3);
    assert_eq!(utf16_to_char_col(line, 3), 2);
    assert_eq!(char_col_to_utf16(line, 1), 1);
}

#[test]
fn clamps_past_end_of_line() {
    assert_eq!(char_col_to_utf16("ab", 10), 2);
    assert_eq!(utf16_to_char_col("ab", 10), 2);
}

#[test]
fn language_ids() {
    assert_eq!(lsp_language_id(Path::new("a.ino")), Some("cpp"));
    assert_eq!(lsp_language_id(Path::new("a.h")), Some("cpp"));
    assert_eq!(lsp_language_id(Path::new("a.ts")), Some("typescript"));
    assert_eq!(lsp_language_id(Path::new("a.tsx")), Some("typescriptreact"));
    assert_eq!(lsp_language_id(Path::new("a.jsx")), Some("javascriptreact"));
    assert_eq!(lsp_language_id(Path::new("a.mjs")), Some("javascript"));
    assert_eq!(lsp_language_id(Path::new("a.md")), None);
}

#[test]
fn batcher_waits_300ms_after_last_keystroke() {
    let mut b = ChangeBatcher::new(Duration::from_millis(300));
    let t0 = Instant::now();
    let mut dues = 0;
    for i in 0..10 {
        let now = t0 + Duration::from_millis(i * 50);
        b.edited(now);
        if b.due(now) {
            dues += 1;
        }
    }
    let last = t0 + Duration::from_millis(450);
    assert!(!b.due(last + Duration::from_millis(100)));
    assert!(b.due(last + Duration::from_millis(300)));
    assert!(!b.due(last + Duration::from_millis(900)));
    assert_eq!(dues, 0);
}

#[test]
fn flush_now_only_when_pending() {
    let mut b = ChangeBatcher::new(Duration::from_millis(300));
    assert!(!b.flush_now());
    b.edited(Instant::now());
    assert!(b.flush_now());
    assert!(!b.flush_now());
}

#[test]
fn versions_increase_per_document() {
    let mut d = OpenDocs::default();
    assert_eq!(d.open("file:///a"), Some(1));
    assert_eq!(d.open("file:///a"), None);
    assert_eq!(d.next_version("file:///a"), 2);
    assert_eq!(d.next_version("file:///a"), 3);
    assert_eq!(d.open("file:///b"), Some(1));
    assert!(d.close("file:///a"));
    assert!(!d.close("file:///a"));
    assert_eq!(d.open("file:///a"), Some(1));
}

#[test]
fn change_replaces_whole_old_document_with_a_range() {
    // arduino-language-server panics on a change without range: always send one.
    let c = zeus_lsp::document::whole_document_change("ab\ncñ😀", "nuevo");
    assert_eq!(c["text"], "nuevo");
    assert_eq!(c["range"]["start"], serde_json::json!({"line": 0, "character": 0}));
    assert_eq!(c["range"]["end"], serde_json::json!({"line": 1, "character": 4}));
    let c = zeus_lsp::document::whole_document_change("x\n", "y");
    assert_eq!(c["range"]["end"], serde_json::json!({"line": 1, "character": 0}));
}

#[test]
fn parses_typescript_diagnostics_with_related_information() {
    let params = serde_json::json!({"uri": "file:///c%3A/x/app.ts", "diagnostics": [{
        "range": {"start": {"line": 1, "character": 7}, "end": {"line": 1, "character": 17}},
        "message": "Property 'toUpperCas' does not exist", "severity": 1, "code": 2551, "source": "typescript",
        "relatedInformation": [{"location": {"uri": "file:///c%3A/x/lib.es5.d.ts",
            "range": {"start": {"line": 505, "character": 4}, "end": {"line": 505, "character": 26}}},
            "message": "'toUpperCase' is declared here."}]
    }, {"bogus": true}]});
    let list = zeus_lsp::document::parse_diagnostics(&params);
    assert_eq!(list.len(), 1, "a bad entry must not hide the good ones");
    assert_eq!(list[0].range.start.character, 7);
    assert_eq!(list[0].severity, Some(lsp_types::DiagnosticSeverity::ERROR));
}

#[test]
fn empty_span_is_made_visible_inside_the_line() {
    use zeus_lsp::document::visible_span;
    assert_eq!(visible_span(7, 7, 7), (6, 7), "at end of line: mark the last char");
    assert_eq!(visible_span(7, 2, 2), (2, 3));
    assert_eq!(visible_span(0, 0, 0), (0, 0));
    assert_eq!(visible_span(7, 1, 4), (1, 4));
}

#[test]
fn completions_are_filtered_by_the_word_being_typed() {
    use lsp_types::CompletionItem;
    use zeus_lsp::document::{filter_completions, word_before};
    let item = |label: &str, filter: Option<&str>, sort: &str| CompletionItem {
        label: label.into(),
        filter_text: filter.map(Into::into),
        sort_text: Some(sort.into()),
        ..Default::default()
    };
    assert_eq!(word_before("  digitalW"), "digitalW");
    assert_eq!(word_before("nombre."), "");
    assert_eq!(word_before("x = n_ombre"), "n_ombre");
    let items = vec![
        item("AbortController", None, "15"),
        item("toUpperCase", Some(".toUpperCase"), "11"),
        item("toLowerCase", Some(".toLowerCase"), "11"),
        item("nombre", None, "11"),
    ];
    let labels = |v: Vec<CompletionItem>| v.into_iter().map(|i| i.label).collect::<Vec<_>>();
    assert_eq!(labels(filter_completions(items.clone(), "toU")), vec!["toUpperCase"]);
    assert_eq!(labels(filter_completions(items.clone(), "NOM")), vec!["nombre"], "case-insensitive");
    assert_eq!(labels(filter_completions(items.clone(), "")).len(), 4);
    assert_eq!(labels(filter_completions(items, ""))[0], "nombre", "sorted by sortText then label");
}

#[test]
fn items_without_text_edit_replace_only_the_current_word() {
    use lsp_types::{CompletionItem, CompletionTextEdit, Position};
    use zeus_lsp::document::with_word_edits;
    let plain = CompletionItem { label: "toUpperCase".into(), ..Default::default() };
    let insert = CompletionItem { label: "x".into(), insert_text: Some("toLowerCase".into()), ..Default::default() };
    let own = CompletionItem {
        label: "at".into(),
        text_edit: Some(CompletionTextEdit::Edit(lsp_types::TextEdit::new(
            lsp_types::Range::new(Position::new(4, 6), Position::new(4, 7)),
            ".at".into(),
        ))),
        ..Default::default()
    };
    // "nombre.toU" with the cursor at char 10 on line 4: the word "toU" starts at 7.
    let out = with_word_edits(vec![plain, insert, own.clone()], 4, 7, 10);
    let edit = |i: &CompletionItem| match i.text_edit.clone() {
        Some(CompletionTextEdit::Edit(e)) => (e.range.start.character, e.range.end.character, e.new_text),
        _ => panic!("no edit"),
    };
    assert_eq!(edit(&out[0]), (7, 10, "toUpperCase".to_string()));
    assert_eq!(edit(&out[1]), (7, 10, "toLowerCase".to_string()));
    assert_eq!(out[2], own, "the server's own edit is kept");
}
