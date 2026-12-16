//! "▶ e2e" in the PR card: the project's e2e scripts and the specs the PR touched.
use zeus_app::model::e2e::*;

const PKG: &str = r#"{"scripts":{"dev":"next dev","e2e:install":"playwright install chromium","e2e":"npm run build && x","e2e:core":"y","e2e:check-tiers":"node z","test:e2e":"playwright test","lint":"eslint"}}"#;

#[test]
fn scripts_that_run_e2e() {
    assert_eq!(e2e_scripts(PKG), vec!["e2e".to_string(), "e2e:core".to_string(), "test:e2e".to_string()]);
    assert!(e2e_scripts("{}").is_empty());
}

#[test]
fn specs_of_the_pr() {
    let files = vec!["e2e/specs/schedule/agenda-mobile.spec.ts".to_string(), "src/a.tsx".to_string(), "src/a.test.tsx".to_string(), "tests/e2e/login.spec.js".to_string()];
    assert_eq!(pr_e2e_specs(&files), vec!["e2e/specs/schedule/agenda-mobile.spec.ts".to_string(), "tests/e2e/login.spec.js".to_string()]);
    assert_eq!(playwright_command(&pr_e2e_specs(&files)), "npx playwright test e2e/specs/schedule/agenda-mobile.spec.ts tests/e2e/login.spec.js");
}
