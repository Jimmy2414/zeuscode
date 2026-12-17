//! Update alert: the latest GitHub release vs the running version.
use zeus_app::model::update::*;

const JSON: &str = r#"{"tag_name":"v0.2.0","assets":[
  {"name":"notes.txt","browser_download_url":"https://x/notes.txt"},
  {"name":"ZeusCode-Setup-0.2.0.exe","browser_download_url":"https://github.com/Jimmy2414/zeuscode/releases/download/v0.2.0/ZeusCode-Setup-0.2.0.exe"}]}"#;

#[test]
fn reads_version_and_setup_url() {
    let r = parse_release(JSON).unwrap();
    assert_eq!(r.version, (0, 2, 0));
    assert!(r.url.ends_with("ZeusCode-Setup-0.2.0.exe"));
}

#[test]
fn newer_only_when_bigger() {
    assert!(is_newer((0, 2, 0), "0.1.0"));
    assert!(is_newer((0, 1, 1), "0.1.0"));
    assert!(!is_newer((0, 1, 0), "0.1.0"));
    assert!(!is_newer((0, 0, 9), "0.1.0"));
    assert!(is_newer((1, 0, 0), "0.9.9"));
}

#[test]
fn broken_or_private_answers_mean_no_update() {
    assert!(parse_release(r#"{"message":"Not Found"}"#).is_none());
    assert!(parse_release("not json").is_none());
    assert!(parse_release(r#"{"tag_name":"v0.3.0","assets":[]}"#).is_none(), "no Setup attached");
}

#[test]
fn reads_the_changelog_without_the_install_section() {
    let json = r###"{"tag_name":"v0.2.2","body":"Arreglos.\n\n## Novedades\n- Uno\n\n## Instalar o actualizar\nBajá el Setup.\n","assets":[{"name":"ZeusCode-Setup-0.2.2.exe","browser_download_url":"https://x/ZeusCode-Setup-0.2.2.exe"}]}"###;
    let r = parse_release(json).unwrap();
    assert_eq!(r.notes, "Arreglos.\n\n## Novedades\n- Uno");
    let none = parse_release(JSON).unwrap();
    assert_eq!(none.notes, "");
}
