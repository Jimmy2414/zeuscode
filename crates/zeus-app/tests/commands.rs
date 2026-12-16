use zeus_app::model::commands::{all, filter, fuzzy_score, CommandId};

fn keys(lang: &str) -> toml::Table {
    let text = std::fs::read_to_string(format!("{}/../zeus-core/locales/{lang}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap();
    text.parse::<toml::Table>().unwrap()
}

#[test]
fn every_command_has_both_locales() {
    let (es, en) = (keys("es"), keys("en"));
    for c in all() {
        assert!(es.contains_key(c.label_key), "falta {} en es", c.label_key);
        assert!(en.contains_key(c.label_key), "falta {} en en", c.label_key);
    }
}

#[test]
fn fuzzy_matches_subsequence() {
    assert!(fuzzy_score("cgh", "Conectar con GitHub").is_some());
    assert!(fuzzy_score("xyz", "Conectar con GitHub").is_none());
    assert_eq!(fuzzy_score("", "Algo"), Some(0));
}

#[test]
fn fuzzy_ignores_case_and_accents() {
    assert!(fuzzy_score("busqueda", "Búsqueda en el proyecto").is_some());
    assert!(fuzzy_score("PESTANA", "Cerrar pestaña").is_some());
}

#[test]
fn filter_ranks_word_starts_first() {
    let labels = vec![
        (CommandId::Quit, "Cerrar todo el editor remoto".to_string()),
        (CommandId::ToggleTerminal, "Mostrar u ocultar la terminal".to_string()),
    ];
    assert_eq!(filter("term", &labels), vec![CommandId::ToggleTerminal, CommandId::Quit]);
    assert_eq!(filter("zzz", &labels), Vec::<CommandId>::new());
}

#[test]
fn empty_query_returns_all_in_order() {
    let labels: Vec<(CommandId, String)> = all().iter().map(|c| (c.id, c.label_key.to_string())).collect();
    assert_eq!(filter("", &labels), all().iter().map(|c| c.id).collect::<Vec<_>>());
}

#[test]
fn assistant_command_has_ctrl_l() {
    assert_eq!(zeus_app::model::commands::spec(CommandId::ToggleAssistant).shortcut, Some("Ctrl+L"));
}
