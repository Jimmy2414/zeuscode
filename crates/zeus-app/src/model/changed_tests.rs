//! 🧪 "Correr los tests de lo que cambió": the command that runs only the tests related to the
//! changed files, with the project's own runner.

fn is_code(f: &str) -> bool {
    matches!(f.rsplit('.').next(), Some("js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" | "vue" | "svelte"))
}

/// (program, args) for `package.json` and the changed files; `None` when nothing applies.
pub fn test_command(package_json: &str, changed: &[String]) -> Option<(String, Vec<String>)> {
    let v: serde_json::Value = serde_json::from_str(package_json).ok()?;
    let has = |name: &str| v["devDependencies"].get(name).is_some() || v["dependencies"].get(name).is_some();
    let code: Vec<String> = changed.iter().filter(|f| is_code(f)).cloned().collect();
    if has("vitest") {
        if code.is_empty() {
            return None;
        }
        let mut args = vec!["vitest".to_string(), "related".to_string(), "--run".to_string()];
        args.extend(code);
        return Some(("npx".into(), args));
    }
    if has("jest") {
        if code.is_empty() {
            return None;
        }
        let mut args = vec!["jest".to_string(), "--findRelatedTests".to_string()];
        args.extend(code);
        return Some(("npx".into(), args));
    }
    v["scripts"].get("test").map(|_| ("npm".to_string(), vec!["test".to_string()]))
}
