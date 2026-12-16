use serde_json::Value;
use zeus_lsp::document::{minimal_change, DocTable, Sync};

/// Applies an LSP contentChange (UTF-16 positions) to `old`, like a server would.
fn apply(old: &str, change: &Value) -> String {
    let pos = |p: &Value| -> usize {
        let (line, col) = (p["line"].as_u64().unwrap() as usize, p["character"].as_u64().unwrap() as usize);
        let mut byte = 0;
        for (i, l) in old.split('\n').enumerate() {
            if i == line {
                let mut units = 0;
                for (b, c) in l.char_indices() {
                    if units >= col {
                        return byte + b;
                    }
                    units += c.len_utf16();
                }
                return byte + l.len();
            }
            byte += l.len() + 1;
        }
        old.len()
    };
    let (s, e) = (pos(&change["range"]["start"]), pos(&change["range"]["end"]));
    format!("{}{}{}", &old[..s], change["text"].as_str().unwrap(), &old[e..])
}

#[test]
fn minimal_change_sends_only_what_changed() {
    let c = minimal_change("hola mundo", "hola mundo!");
    assert_eq!(c["text"], "!");
    assert_eq!(c["range"]["start"], serde_json::json!({"line": 0, "character": 10}));
    let c = minimal_change("a😀b\nc", "a😀Xb\nc");
    assert_eq!(c["text"], "X");
    assert_eq!(c["range"]["start"]["character"], 3, "emoji counts as 2 UTF-16 units");
}

#[test]
fn minimal_change_applies_back_to_the_new_text() {
    let cases = [
        ("", "hola"),
        ("hola", ""),
        ("abc\ndef", "abef"),
        ("void setup() {\r\n}\r\n", "void setup() {\r\n  x;\r\n}\r\n"),
        ("línea ñ😀 uno\ndos", "línea ñ😀 UNO\ndos\ntres"),
        ("aaaa", "aa"),
        ("x\r\ny", "x\ny"),
        ("😀😀", "😀"),
    ];
    for (old, new) in cases {
        assert_eq!(apply(old, &minimal_change(old, new)), new, "{old:?} -> {new:?}");
    }
}

#[test]
fn doc_table_tracks_each_document_per_server() {
    let mut t = DocTable::default();
    assert!(matches!(t.sync("u1", 10, "a"), Sync::Open { version: 1 }));
    assert!(matches!(t.sync("u1", 10, "a"), Sync::Same));
    match t.sync("u1", 10, "ab") {
        Sync::Change { version, change } => {
            assert_eq!(version, 2);
            assert_eq!(change["text"], "b");
        }
        _ => panic!("expected a change"),
    }
    // A new server for the same file (board changed) must get its own didOpen.
    assert!(matches!(t.sync("u1", 20, "ab"), Sync::Open { version: 1 }));
    assert!(matches!(t.sync("u2", 30, "z"), Sync::Open { .. }));
    // Forgetting one server leaves the others' documents alone.
    assert_eq!(t.forget(20), vec!["u1".to_string()]);
    assert!(matches!(t.sync("u2", 30, "z"), Sync::Same));
    assert!(matches!(t.sync("u1", 20, "ab"), Sync::Open { .. }));
    assert_eq!(t.close("u1"), Some(20));
    assert_eq!(t.close("u1"), None);
}
