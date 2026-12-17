//! 2-C: the three AI modes.
use zeus_app::model::modes::*;

#[test]
fn ids_round_trip_and_default() {
    for m in AiMode::ALL {
        assert_eq!(AiMode::from_id(m.id()), Some(m));
    }
    assert_eq!(AiMode::from_id("otro"), None);
    assert_eq!(AiMode::default(), AiMode::Directo);
}

#[test]
fn pistas_uses_claude_plan_mode() {
    assert_eq!(AiMode::Pistas.acp_mode(), "plan");
    assert_eq!(AiMode::Guiado.acp_mode(), "default");
    // ⚡ Directo edits without asking (Claude Code's acceptEdits); commands still ask.
    assert_eq!(AiMode::Directo.acp_mode(), "acceptEdits");
}

#[test]
fn instructions_say_the_rules() {
    assert!(instructions(AiMode::Pistas).unwrap().contains("NO escribas la solución"));
    assert!(instructions(AiMode::Guiado).unwrap().contains("2 o 3 opciones"));
    assert!(instructions(AiMode::Directo).is_none(), "Directo sends nothing extra");
}

#[test]
fn options_in_an_answer() {
    let text = "Hay tres caminos:\n\n**Opción A — usar un Map**\npros...\n\n**Opción B: un array ordenado**\n\nOpción C) memoizar\n";
    assert_eq!(options_in(text), vec!['A', 'B', 'C']);
    assert_eq!(options_in("La opción A del menú…"), Vec::<char>::new(), "only options that start a line");
    assert_eq!(options_in("### Opción A\n### Opción A\n"), vec!['A'], "no repeats");
}
