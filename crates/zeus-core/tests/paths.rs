//! ZeusCode's folders: on Windows the usual env vars; never a relative path.
#[test]
fn folders_are_absolute() {
    for p in [zeus_core::paths::home(), zeus_core::paths::config_base(), zeus_core::paths::data_base()] {
        assert!(p.is_absolute(), "{p:?}");
    }
}

#[cfg(windows)]
#[test]
fn windows_uses_appdata() {
    assert_eq!(zeus_core::paths::config_base(), std::path::PathBuf::from(std::env::var("APPDATA").unwrap()));
    assert_eq!(zeus_core::paths::data_base(), std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()));
}
