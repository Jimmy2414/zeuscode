//! "▶ e2e" in the PR card of Git: the `package.json` scripts that run e2e tests, and only the
//! specs the PR changed (Playwright).

/// Scripts whose name says e2e, except installing browsers or checking tiers.
pub fn e2e_scripts(package_json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(package_json) else { return Vec::new() };
    let Some(scripts) = v["scripts"].as_object() else { return Vec::new() };
    scripts.keys().filter(|k| k.contains("e2e") && !k.contains("install") && !k.contains("check")).cloned().collect()
}

/// The PR's files that are e2e specs (under an `e2e` folder, `.spec`/`.test` files).
pub fn pr_e2e_specs(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|f| {
            let f = f.replace('\\', "/");
            f.split('/').any(|part| part == "e2e") && (f.contains(".spec.") || f.contains(".test."))
        })
        .cloned()
        .collect()
}

pub fn playwright_command(specs: &[String]) -> String {
    format!("npx playwright test {}", specs.join(" "))
}
