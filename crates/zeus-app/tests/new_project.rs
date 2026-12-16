use std::path::PathBuf;
use zeus_app::model::new_project::{commands, generator_outcome, should_open, Outcome, validate, vite_tailwind_patch, Kind, NewProject};
use zeus_core::testutil::TempDir;

fn next(parent: PathBuf) -> NewProject {
    NewProject { kind: Kind::Next, name: "mi-app".into(), parent, ..NewProject::default() }
}

#[test]
fn defaults_match_spec() {
    let p = NewProject::default();
    assert!(p.ts && p.tailwind && p.eslint && p.app_router && !p.src_dir);
}

#[test]
fn next_command_matches_spec() {
    let p = next(PathBuf::from("C:/x"));
    assert_eq!(
        commands(&p),
        vec![r#"npx --yes create-next-app@latest mi-app --ts --tailwind --eslint --app --no-src-dir --use-npm --import-alias "@/*" --yes"#]
    );
    let q = NewProject { ts: false, tailwind: false, eslint: false, app_router: false, src_dir: true, ..p };
    assert_eq!(
        commands(&q),
        vec![r#"npx --yes create-next-app@latest mi-app --js --no-tailwind --no-eslint --no-app --src-dir --use-npm --import-alias "@/*" --yes"#]
    );
}

#[test]
fn vite_ts_tailwind_commands() {
    let p = NewProject { kind: Kind::Vite, ..next(PathBuf::from("C:/x")) };
    assert_eq!(
        commands(&p),
        vec!["npm create vite@latest mi-app -- --template react-ts", "cd mi-app", "npm install", "npm install tailwindcss @tailwindcss/vite"]
    );
    let q = NewProject { ts: false, tailwind: false, ..p };
    assert_eq!(commands(&q), vec!["npm create vite@latest mi-app -- --template react", "cd mi-app", "npm install"]);
}

#[test]
fn name_validation() {
    let t = TempDir::new("np");
    std::fs::create_dir_all(t.path().join("ya-existe")).unwrap();
    for bad in ["Mi App", "", "-x", "a/b", "MiApp", "x..y"] {
        let p = NewProject { name: bad.into(), ..next(t.path().to_path_buf()) };
        assert_eq!(validate(&p), Err("newp.invalid_name"), "{bad:?}");
    }
    assert_eq!(validate(&NewProject { name: "mi-app2".into(), ..next(t.path().to_path_buf()) }), Ok(()));
    assert_eq!(validate(&NewProject { name: "ya-existe".into(), ..next(t.path().to_path_buf()) }), Err("newp.exists"));
    assert_eq!(validate(&NewProject { name: "ok".into(), ..next(t.path().join("no-hay")) }), Err("newp.no_parent"));
}

#[test]
fn outcome_opens_only_on_success() {
    assert!(!should_open(false, true));
    assert!(!should_open(true, false));
    assert!(should_open(true, true));
}

#[test]
fn vite_config_gets_plugin() {
    let cfg = "import { defineConfig } from 'vite'\nimport react from '@vitejs/plugin-react'\n\nexport default defineConfig({\n  plugins: [react()],\n})\n";
    let out = vite_tailwind_patch(cfg);
    assert!(out.starts_with("import tailwindcss from '@tailwindcss/vite'\n"), "{out}");
    assert!(out.contains("plugins: [react(), tailwindcss()]"), "{out}");
    // applying twice changes nothing
    assert_eq!(vite_tailwind_patch(&out), out);
}

#[test]
fn generator_outcome_follows_its_own_process() {
    // still running
    assert_eq!(generator_outcome(Some(7), 7, None), Outcome::Waiting);
    // finished
    assert_eq!(generator_outcome(Some(7), 7, Some(true)), Outcome::Finished(true));
    assert_eq!(generator_outcome(Some(7), 7, Some(false)), Outcome::Finished(false));
    // stopped by Cancelar
    assert_eq!(generator_outcome(None, 7, None), Outcome::Cancelled);
    // replaced by another program (▶): its exit code is not the generator's
    assert_eq!(generator_outcome(Some(9), 7, Some(true)), Outcome::Cancelled);
}

#[test]
fn templates_become_a_request_for_claude() {
    use zeus_app::model::new_project::{template_prompt, Template};
    assert_eq!(template_prompt(Template::None, "x"), None);
    let p = template_prompt(Template::Crud, "turnos").unwrap();
    assert!(p.contains("turnos") && p.contains("login") && p.contains("Supabase"));
    assert!(template_prompt(Template::Landing, "x").unwrap().contains("landing"));
    assert!(template_prompt(Template::Ecommerce, "x").unwrap().contains("carrito"));
    assert!(template_prompt(Template::Api, "x").unwrap().contains("API REST"));
    assert_eq!(Template::ALL.len(), 5);
}
