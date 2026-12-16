//! 🧪 Run the tests of what changed.
use zeus_app::model::changed_tests::test_command;

#[test]
fn vitest_runs_related_files() {
    let pkg = r#"{"devDependencies":{"vitest":"^3"},"scripts":{"test":"vitest"}}"#;
    let (prog, args) = test_command(pkg, &["src/a.ts".into(), "README.md".into()]).unwrap();
    assert_eq!(prog, "npx");
    assert_eq!(args, vec!["vitest", "related", "--run", "src/a.ts"]);
}

#[test]
fn jest_finds_related_tests() {
    let pkg = r#"{"devDependencies":{"jest":"^29"}}"#;
    let (_, args) = test_command(pkg, &["lib/x.js".into()]).unwrap();
    assert_eq!(args, vec!["jest", "--findRelatedTests", "lib/x.js"]);
}

#[test]
fn falls_back_to_npm_test_and_none_without_tests() {
    let pkg = r#"{"scripts":{"test":"node test.js"}}"#;
    assert_eq!(test_command(pkg, &["a.js".into()]), Some(("npm".into(), vec!["test".into()])));
    assert_eq!(test_command(r#"{"scripts":{}}"#, &["a.js".into()]), None);
    assert_eq!(test_command(r#"{"devDependencies":{"vitest":"1"}}"#, &["notas.md".into()]), None, "no code changed");
}
