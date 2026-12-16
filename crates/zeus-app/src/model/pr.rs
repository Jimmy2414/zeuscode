//! 🔀 Crear PR (with the official `gh` CLI, which holds the login) and the CI badge of the branch.

/// A team issue key in the branch name (`ABC-412`), uppercased: Linear links a PR that says
/// "Closes ABC-412" through its GitHub integration.
pub fn issue_key(branch: &str) -> Option<String> {
    let up = branch.to_uppercase();
    let b = up.as_bytes();
    for i in 0..b.len() {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let letters = b[i..].iter().take_while(|c| c.is_ascii_uppercase()).count();
        if letters < 2 || b.get(i + letters) != Some(&b'-') {
            continue;
        }
        let digits = b[i + letters + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            return Some(up[i..i + letters + 1 + digits].to_string());
        }
    }
    None
}

/// The newest commit's subject, or the branch name in words.
pub fn pr_title(branch: &str, commits: &[String]) -> String {
    match commits.first() {
        Some(c) => c.clone(),
        None => branch.rsplit('/').next().unwrap_or(branch).replace(['-', '_'], " "),
    }
}

/// The commits as a list, and "Closes KEY" when the branch names an issue.
pub fn pr_body(commits: &[String], issue: Option<&str>) -> String {
    let mut body = String::from("## Cambios\n\n");
    for c in commits {
        body.push_str(&format!("- {c}\n"));
    }
    if let Some(k) = issue {
        body.push_str(&format!("\nCloses {k}\n"));
    }
    body
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ci {
    Running,
    Passed,
    Failed,
}

/// `gh run list --limit 1 --json status,conclusion` → the latest run's state.
pub fn parse_ci(json: &str) -> Option<Ci> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let run = v.as_array()?.first()?;
    if run["status"].as_str()? != "completed" {
        return Some(Ci::Running);
    }
    Some(if run["conclusion"].as_str() == Some("success") { Ci::Passed } else { Ci::Failed })
}

/// The branch a PR usually goes to: develop, then main, then master, else any other branch.
pub fn suggested_base(branches: &[String], current: &str) -> Option<String> {
    ["develop", "main", "master"]
        .iter()
        .find(|b| branches.iter().any(|x| x == *b) && **b != current)
        .map(|b| b.to_string())
        .or_else(|| branches.iter().find(|b| *b != current).cloned())
}
