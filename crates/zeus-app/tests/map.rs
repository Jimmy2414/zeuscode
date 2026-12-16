use std::path::{Path, PathBuf};
use zeus_app::model::map::{apply, can_move, changed_lines, LineChange, folder_tree, include_edits, undo, workspace_edit_to_files, FileEdit, MovePlan};
use zeus_core::testutil::TempDir;

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap()
}

#[test]
fn tree_counts_and_skips() {
    let t = TempDir::new("tree");
    let r = t.path();
    write(r, "a.txt", "");
    write(r, "src/x.ts", "");
    write(r, "src/y.ts", "");
    write(r, "src/lib/z.ts", "");
    write(r, "node_modules/p/i.js", "");
    write(r, ".gitignore", "build/\n");
    write(r, "build/out.js", "");
    let tree = folder_tree(r);
    assert_eq!(tree.files, 2); // a.txt and .gitignore
    let names: Vec<&str> = tree.children.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["src"]);
    assert_eq!(tree.children[0].files, 2);
    assert_eq!(tree.children[0].children[0].name, "lib");
    assert_eq!(tree.children[0].children[0].files, 1);
}

#[test]
fn move_checks() {
    let t = TempDir::new("checks");
    let r = t.path();
    write(r, "a/inner/x.txt", "");
    write(r, "b/a/y.txt", "");
    write(r, "c/z.txt", "");
    assert_eq!(can_move(&r.join("a"), &r.join("a/inner")), Err("map.into_itself"));
    assert_eq!(can_move(&r.join("a"), &r.join("a")), Err("map.into_itself"));
    assert_eq!(can_move(&r.join("a"), &r.join("b")), Err("map.exists"));
    assert_eq!(can_move(&r.join("a"), r), Err("map.same"));
    assert_eq!(can_move(&r.join("a"), &r.join("c")), Ok(r.join("c").join("a")));
}

#[test]
fn workspace_edit_applies_utf16_ranges() {
    let file = PathBuf::from("C:\\p\\src\\app.ts");
    let text = "// ñ 😀 x\nimport { a } from './lib/a';\n";
    // the import string starts after `from '` on line 1; replace ./lib/a with ./core/lib/a
    let edit = serde_json::json!({
        "changes": {
            "file:///C:/p/src/app.ts": [
                { "range": { "start": { "line": 1, "character": 19 }, "end": { "line": 1, "character": 26 } }, "newText": "./core/lib/a" }
            ]
        }
    });
    let out = workspace_edit_to_files(&edit, |p| (p == file).then(|| text.to_string()));
    assert_eq!(out, vec![FileEdit { path: file.clone(), old_text: text.to_string(), new_text: "// ñ 😀 x\nimport { a } from './core/lib/a';\n".into() }]);
    // a line with an emoji before the edited range: UTF-16 columns, not bytes or chars
    let edit2 = serde_json::json!({
        "documentChanges": [{
            "textDocument": { "uri": "file:///C:/p/src/app.ts", "version": 1 },
            "edits": [{ "range": { "start": { "line": 0, "character": 8 }, "end": { "line": 0, "character": 9 } }, "newText": "y" }]
        }]
    });
    let out = workspace_edit_to_files(&edit2, |p| (p == file).then(|| text.to_string()));
    assert_eq!(out[0].new_text, "// ñ 😀 y\nimport { a } from './lib/a';\n");
}

#[test]
fn include_paths_rewritten() {
    let t = TempDir::new("incl");
    let r = t.path();
    write(r, "sketch/sketch.ino", "#include \"../lib/motor.h\"\n#include <Servo.h>\n");
    write(r, "lib/motor.h", "#include \"pins.h\"\n#include \"../sketch/config.h\"\n");
    write(r, "lib/pins.h", "");
    write(r, "sketch/config.h", "");
    let mut edits = include_edits(r, &r.join("lib"), &r.join("src").join("lib"));
    edits.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(edits[0].path, r.join("lib").join("motor.h"));
    assert_eq!(edits[0].new_text, "#include \"pins.h\"\n#include \"../../sketch/config.h\"\n");
    assert_eq!(edits[1].path, r.join("sketch").join("sketch.ino"));
    assert_eq!(edits[1].new_text, "#include \"../src/lib/motor.h\"\n#include <Servo.h>\n");
}

/// An edit planned against what is on disk now.
fn fe(path: PathBuf, new_text: &str) -> FileEdit {
    let old_text = std::fs::read_to_string(&path).unwrap_or_default();
    FileEdit { path, old_text, new_text: new_text.into() }
}

fn plan(r: &Path, src: &str, dest: &str, edits: Vec<FileEdit>) -> MovePlan {
    MovePlan { src: r.join(src), dest: r.join(dest), edits, unchecked: Vec::new() }
}

#[test]
fn apply_then_undo_restores() {
    let t = TempDir::new("apply");
    let r = t.path();
    write(r, "lib/a.ts", "export const a = 1;\n");
    write(r, "app.ts", "import { a } from './lib/a';\n");
    let p = plan(r, "lib", "core/lib", vec![fe(r.join("app.ts"), "import { a } from './core/lib/a';\n")]);
    std::fs::create_dir_all(r.join("core")).unwrap();
    let rec = apply(&p).unwrap();
    assert!(r.join("core/lib/a.ts").is_file() && !r.join("lib").exists());
    assert_eq!(read(r, "app.ts"), "import { a } from './core/lib/a';\n");
    let skipped = undo(&rec).unwrap();
    assert!(skipped.is_empty());
    assert!(r.join("lib/a.ts").is_file() && !r.join("core/lib").exists());
    assert_eq!(read(r, "app.ts"), "import { a } from './lib/a';\n");
}

#[test]
fn edits_inside_the_moved_folder_follow_it() {
    let t = TempDir::new("inside");
    let r = t.path();
    write(r, "lib/a.ts", "import x from '../x';\n");
    write(r, "x.ts", "");
    std::fs::create_dir_all(r.join("core")).unwrap();
    let p = plan(r, "lib", "core/lib", vec![fe(r.join("lib/a.ts"), "import x from '../../x';\n")]);
    let rec = apply(&p).unwrap();
    assert_eq!(read(r, "core/lib/a.ts"), "import x from '../../x';\n");
    undo(&rec).unwrap();
    assert_eq!(read(r, "lib/a.ts"), "import x from '../x';\n");
}

#[test]
fn undo_skips_changed_files() {
    let t = TempDir::new("undo-skip");
    let r = t.path();
    write(r, "lib/a.ts", "");
    write(r, "app.ts", "old\n");
    write(r, "other.ts", "old2\n");
    std::fs::create_dir_all(r.join("core")).unwrap();
    let p = plan(
        r,
        "lib",
        "core/lib",
        vec![fe(r.join("app.ts"), "new\n"), fe(r.join("other.ts"), "new2\n")],
    );
    let rec = apply(&p).unwrap();
    std::fs::write(r.join("app.ts"), "new\nlo que escribió el usuario\n").unwrap();
    let skipped = undo(&rec).unwrap();
    assert_eq!(skipped, vec![r.join("app.ts")]);
    assert_eq!(read(r, "app.ts"), "new\nlo que escribió el usuario\n");
    assert_eq!(read(r, "other.ts"), "old2\n");
    assert!(r.join("lib/a.ts").is_file());
}

#[test]
fn failed_rename_restores_edits() {
    let t = TempDir::new("fail");
    let r = t.path();
    write(r, "app.ts", "old\n");
    // src does not exist: the rename fails and the edit is rolled back
    let p = plan(r, "nope", "core/nope", vec![fe(r.join("app.ts"), "new\n")]);
    assert!(apply(&p).is_err());
    assert_eq!(read(r, "app.ts"), "old\n");
}

#[test]
fn moves_folder_with_spaces() {
    let t = TempDir::new("spaces");
    let r = t.path();
    write(r, "mis cosas/á.ts", "");
    std::fs::create_dir_all(r.join("src")).unwrap();
    let dest = can_move(&r.join("mis cosas"), &r.join("src")).unwrap();
    let rec = apply(&MovePlan { src: r.join("mis cosas"), dest: dest.clone(), edits: vec![], unchecked: vec![] }).unwrap();
    assert!(dest.join("á.ts").is_file());
    undo(&rec).unwrap();
    assert!(r.join("mis cosas/á.ts").is_file());
}

/// Needs ZeusCode's typescript-language-server (installed tools); run with `--ignored`.
#[test]
#[ignore]
fn ts_rename_updates_imports() {
    use zeus_app::model::ts_rename::ts_will_rename;
    let server = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join(r"ZeusCode\tools\ts\node_modules\.bin\typescript-language-server.cmd");
    assert!(server.is_file(), "falta {server:?}");
    let t = TempDir::new("tsrename");
    let r = t.path();
    write(r, "tsconfig.json", "{ \"compilerOptions\": { \"strict\": true } }\n");
    write(r, "src/lib/util.ts", "export const util = 1;\n");
    write(r, "src/app.ts", "import { util } from './lib/util';\nconsole.log(util);\n");
    let edit = ts_will_rename(&server, r, &r.join("src/lib"), &r.join("src/core/lib"), std::time::Duration::from_secs(30)).unwrap();
    let files = workspace_edit_to_files(&edit, |p| std::fs::read_to_string(p).ok());
    let app = files.iter().find(|f| f.path.ends_with("app.ts")).unwrap_or_else(|| panic!("{edit}"));
    assert_eq!(app.new_text, "import { util } from './core/lib/util';\nconsole.log(util);\n");
}

#[test]
fn apply_refuses_stale_plan() {
    let t = TempDir::new("stale");
    let r = t.path();
    write(r, "lib/a.ts", "");
    write(r, "app.ts", "import { a } from './lib/a';\n");
    std::fs::create_dir_all(r.join("core")).unwrap();
    let p = plan(r, "lib", "core/lib", vec![fe(r.join("app.ts"), "import { a } from './core/lib/a';\n")]);
    // the user saves app.ts while the plan waits for Mover
    std::fs::write(r.join("app.ts"), "import { a } from './lib/a';\n// nuevo\n").unwrap();
    assert!(apply(&p).is_err());
    assert_eq!(read(r, "app.ts"), "import { a } from './lib/a';\n// nuevo\n");
    assert!(r.join("lib/a.ts").is_file(), "nothing moved");
}

#[test]
fn undo_errors_when_folder_cannot_go_back() {
    let t = TempDir::new("undo-fail");
    let r = t.path();
    write(r, "lib/a.ts", "");
    std::fs::create_dir_all(r.join("core")).unwrap();
    let rec = apply(&plan(r, "lib", "core/lib", vec![])).unwrap();
    // someone re-created lib outside ZeusCode
    std::fs::create_dir_all(r.join("lib")).unwrap();
    assert!(undo(&rec).is_err());
    assert!(r.join("core/lib/a.ts").is_file());
}

#[test]
fn tree_lists_file_names_sorted() {
    let t = TempDir::new("names");
    let r = t.path();
    write(r, "src/b.ts", "");
    write(r, "src/A.tsx", "");
    write(r, "src/lib/z.ts", "");
    let tree = folder_tree(r);
    assert_eq!(tree.children[0].file_names, vec!["A.tsx", "b.ts"]);
    assert_eq!(tree.children[0].children[0].file_names, vec!["z.ts"]);
}

#[test]
fn changed_lines_pairs_before_and_after() {
    let old = "import { a } from './lib/a';\nconst x = 1;\nimport b from \"../lib/b\";\n";
    let new = "import { a } from './core/lib/a';\nconst x = 1;\nimport b from \"../core/lib/b\";\n";
    assert_eq!(
        changed_lines(old, new),
        vec![
            LineChange { line: 1, before: "import { a } from './lib/a';".into(), after: "import { a } from './core/lib/a';".into() },
            LineChange { line: 3, before: "import b from \"../lib/b\";".into(), after: "import b from \"../core/lib/b\";".into() },
        ]
    );
    // different line counts: still shows where it starts to differ, never panics
    let c = changed_lines("a\nb\n", "a\nb2\nc\n");
    assert_eq!(c[0], LineChange { line: 2, before: "b".into(), after: "b2".into() });
}

#[test]
fn moves_a_single_file_and_undoes() {
    let t = TempDir::new("file move");
    let r = t.path();
    write(r, "components/Button.tsx", "export const B = 1;\n");
    write(r, "ui/Card.tsx", "");
    write(r, "app/page.tsx", "import { B } from '../components/Button';\n");
    let dest = can_move(&r.join("components/Button.tsx"), &r.join("ui")).unwrap();
    assert_eq!(dest, r.join("ui/Button.tsx"));
    let p = MovePlan {
        src: r.join("components/Button.tsx"),
        dest,
        edits: vec![fe(r.join("app/page.tsx"), "import { B } from '../ui/Button';\n")],
        unchecked: vec![],
    };
    let rec = apply(&p).unwrap();
    assert_eq!(read(r, "ui/Button.tsx"), "export const B = 1;\n");
    assert_eq!(read(r, "app/page.tsx"), "import { B } from '../ui/Button';\n");
    assert!(undo(&rec).unwrap().is_empty());
    assert!(r.join("components/Button.tsx").is_file());
    assert_eq!(read(r, "app/page.tsx"), "import { B } from '../components/Button';\n");
}

#[test]
#[ignore]
fn ts_rename_of_a_file_updates_imports() {
    use zeus_app::model::ts_rename::ts_will_rename;
    let server = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join(r"ZeusCode\tools\ts\node_modules\.bin\typescript-language-server.cmd");
    let t = TempDir::new("tsrename file");
    let r = t.path();
    write(r, "tsconfig.json", "{ \"compilerOptions\": { \"strict\": true } }\n");
    write(r, "src/components/Button.ts", "export const B = 1;\n");
    write(r, "src/ui/Card.ts", "export const C = 1;\n");
    write(r, "src/app.ts", "import { B } from './components/Button';\nconsole.log(B);\n");
    let edit = ts_will_rename(&server, r, &r.join("src/components/Button.ts"), &r.join("src/ui/Button.ts"), std::time::Duration::from_secs(30)).unwrap();
    let files = workspace_edit_to_files(&edit, |p| std::fs::read_to_string(p).ok());
    let app = files.iter().find(|f| f.path.ends_with("app.ts")).unwrap_or_else(|| panic!("{edit}"));
    assert_eq!(app.new_text, "import { B } from './ui/Button';\nconsole.log(B);\n");
}
