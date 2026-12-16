//! Stage 3 tasks done by the AI: architecture (new / review) and "create a test".
use zeus_app::model::ai_tasks::*;

#[test]
fn new_architecture_asks_first_then_offers_options() {
    let p = architecture_new();
    assert!(p.contains("qué app"));
    assert!(p.contains("**Opción A"));
    assert!(p.contains("diagrama"));
}

#[test]
fn review_lists_improvements_by_impact() {
    let p = architecture_review("mi-tienda", &["src/app/page.tsx".into(), "package.json".into()]);
    assert!(p.contains("mi-tienda"));
    assert!(p.contains("impacto"));
    assert!(p.contains("src/app/page.tsx"));
}

#[test]
fn test_request_uses_the_project_runner() {
    let p = create_test("src/lib/precio.ts", 12, "export function total(a: number) {", Some("vitest"));
    assert!(p.contains("src/lib/precio.ts:12"));
    assert!(p.contains("Vitest"));
    assert!(create_test("a.js", 1, "x", None).contains("node:test"));
}
