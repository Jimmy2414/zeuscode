//! `to_blocks`: how prompt parts become ACP content blocks.
use std::path::PathBuf;

use serde_json::json;
use zeus_agent::prompt::to_blocks;
use zeus_agent::types::PromptPart;

fn file(path: &str, unsaved: Option<&str>) -> PromptPart {
    PromptPart::File { path: PathBuf::from(path), unsaved_text: unsaved.map(str::to_owned) }
}

#[test]
fn unsaved_file_travels_as_embedded_resource() {
    let b = to_blocks(&[file("C:\\proj\\x.ts", Some("let a = 1;"))], true);
    assert_eq!(
        b,
        vec![json!({"type":"resource","resource":{"uri":"file:///C:/proj/x.ts","mimeType":"text/plain","text":"let a = 1;"}})]
    );
}

#[test]
fn saved_file_travels_as_resource_link() {
    let b = to_blocks(&[file("C:\\proj\\x.ts", None)], true);
    assert_eq!(b, vec![json!({"type":"resource_link","uri":"file:///C:/proj/x.ts","name":"x.ts"})]);
}

#[test]
fn selection_uri_has_line_range() {
    let p = PromptPart::Selection { path: PathBuf::from("C:\\proj\\x.ts"), first_line: 3, last_line: 7, text: "sel".into() };
    let b = to_blocks(&[p], true);
    assert_eq!(b[0]["type"], "resource");
    assert_eq!(b[0]["resource"]["uri"], "file:///C:/proj/x.ts#L3-7");
    assert_eq!(b[0]["resource"]["text"], "sel");
}

#[test]
fn without_embedded_context_falls_back_to_text() {
    let p = PromptPart::Selection { path: PathBuf::from("C:\\proj\\x.ts"), first_line: 3, last_line: 7, text: "sel".into() };
    let b = to_blocks(&[p, file("C:\\proj\\y.ts", Some("body"))], false);
    assert_eq!(b[0], json!({"type":"text","text":"```C:\\proj\\x.ts:3-7\nsel\n```"}));
    assert_eq!(b[1]["type"], "text");
    assert!(b[1]["text"].as_str().unwrap().contains("body"), "{}", b[1]);
}

#[test]
fn uri_encodes_spaces_and_accents() {
    let b = to_blocks(&[file("C:\\a b é\\x.ts", None)], true);
    assert_eq!(b[0]["uri"], "file:///C:/a%20b%20%C3%A9/x.ts");
}

#[test]
fn pasted_image_travels_as_image_block() {
    let b = to_blocks(&[PromptPart::Text("mirá".into()), PromptPart::Image { mime: "image/png".into(), png: vec![1, 2, 3] }], true);
    assert_eq!(b[1], json!({"type":"image","mimeType":"image/png","data":"AQID"}));
}
