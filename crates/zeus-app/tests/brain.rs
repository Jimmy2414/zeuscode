//! 🧠 Cerebro: the project's note in the user's vault.
use std::path::PathBuf;
use zeus_app::model::brain::*;

fn notes() -> Vec<PathBuf> {
    ["ZeusCode - Editor de código.md", "Peluquería - Turnos.md", "Lavadero - Reservas.md", "Rotisería - App de pedidos.md", "Acme.md"]
        .iter()
        .map(|n| PathBuf::from(r"C:\Personal\03 - Proyectos").join(n))
        .collect()
}

#[test]
fn finds_the_note_by_folder_name() {
    let n = notes();
    assert_eq!(find_project_note(&n, "zeuscode").unwrap().file_name().unwrap(), "ZeusCode - Editor de código.md");
    assert_eq!(find_project_note(&n, "peluqueria-turnos").unwrap().file_name().unwrap(), "Peluquería - Turnos.md");
    assert_eq!(find_project_note(&n, "lavadero").unwrap().file_name().unwrap(), "Lavadero - Reservas.md");
    assert_eq!(find_project_note(&n, "pedidos-app").unwrap().file_name().unwrap(), "Rotisería - App de pedidos.md");
    assert_eq!(find_project_note(&n, "otra-cosa"), None);
}

#[test]
fn current_state_is_the_last_bullets() {
    let text = "# X\n\n## Estado actual\n- uno\n- dos\n- tres\n\n## Experiencias\n- [[a]]\n";
    assert_eq!(current_state(text, 2), vec!["dos".to_string(), "tres".to_string()]);
    assert!(current_state("# sin estado", 3).is_empty());
}

#[test]
fn bullets_lose_markdown_marks() {
    let text = "## Estado actual\n- **2-B.2 terminada** en `etapa2b2`. Ver [[2026-12-15 ZeusCode - algo]].\n";
    assert_eq!(current_state(text, 1), vec!["2-B.2 terminada en etapa2b2. Ver 2026-12-15 ZeusCode - algo.".to_string()]);
}

#[test]
fn generic_words_do_not_pick_another_project() {
    let mut n = notes();
    n.push(PathBuf::from(r"C:\Personal\03 - Proyectos\Barrio - App de vecinos.md"));
    assert_eq!(find_project_note(&n, "acme_ssr_app").unwrap().file_name().unwrap(), "Acme.md");
    assert_eq!(find_project_note(&n, "my-app"), None, "only a generic word: no note rather than a wrong one");
    assert_eq!(find_project_note(&n, "pedidos-app").unwrap().file_name().unwrap(), "Rotisería - App de pedidos.md");
}
