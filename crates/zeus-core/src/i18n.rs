use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

fn table(lang: Lang) -> &'static HashMap<String, String> {
    static ES: OnceLock<HashMap<String, String>> = OnceLock::new();
    static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
    let (cell, src) = match lang {
        Lang::Es => (&ES, include_str!("../locales/es.toml")),
        Lang::En => (&EN, include_str!("../locales/en.toml")),
    };
    cell.get_or_init(|| toml::from_str(src).expect("locale file must be valid TOML"))
}

/// Translated text for `key`. Falls back to Spanish, then to the key itself.
pub fn t(lang: Lang, key: &str) -> String {
    table(lang)
        .get(key)
        .or_else(|| table(Lang::Es).get(key))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// Translated text with `{name}` placeholders filled in.
pub fn tf(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(t(lang, key), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}
