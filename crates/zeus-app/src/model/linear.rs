//! 🎫 Linear through its official GraphQL API. The personal token lives in the Windows Credential
//! Manager (`zeus_core::secret_store`, name `linear`), never in files.

pub const ENDPOINT: &str = "https://api.linear.app/graphql";
pub const TOKEN_NAME: &str = "linear";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    /// The branch name Linear suggests (made from the issue when it gives none).
    pub branch: String,
    pub url: String,
    pub state: String,
    pub started: bool,
    /// The team's "started" workflow state, for "Empezar".
    pub started_state: Option<String>,
}

/// My open issues (not done, not canceled), with what "Empezar" needs.
pub fn issues_query() -> String {
    let q = "query { viewer { assignedIssues(first: 50, filter: { state: { type: { nin: [\"completed\", \"canceled\"] } } }) { nodes { id identifier title branchName url state { name type } team { states(filter: { type: { eq: \"started\" } }) { nodes { id } } } } } } }";
    serde_json::json!({ "query": q }).to_string()
}

fn branch_from(identifier: &str, title: &str) -> String {
    let words: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let words = words.split('-').filter(|w| !w.is_empty()).take(6).collect::<Vec<_>>().join("-");
    format!("{}-{words}", identifier.to_lowercase())
}

pub fn parse_issues(json: &str) -> Result<Vec<Issue>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if let Some(msg) = v["errors"][0]["message"].as_str() {
        return Err(msg.to_string());
    }
    let nodes = v["data"]["viewer"]["assignedIssues"]["nodes"].as_array().ok_or("respuesta inesperada de Linear")?;
    Ok(nodes
        .iter()
        .map(|n| {
            let s = |k: &str| n[k].as_str().unwrap_or_default().to_string();
            let identifier = s("identifier");
            let title = s("title");
            let branch = Some(s("branchName")).filter(|b| !b.is_empty()).unwrap_or_else(|| branch_from(&identifier, &title));
            Issue {
                id: s("id"),
                branch,
                url: s("url"),
                state: n["state"]["name"].as_str().unwrap_or_default().to_string(),
                started: n["state"]["type"].as_str() == Some("started"),
                started_state: n["team"]["states"]["nodes"][0]["id"].as_str().map(str::to_string),
                identifier,
                title,
            }
        })
        .collect())
}

/// Moves the issue to the team's "started" state.
pub fn start_mutation(issue: &str, state: &str) -> String {
    let q = format!("mutation {{ issueUpdate(id: \"{issue}\", input: {{ stateId: \"{state}\" }}) {{ success }} }}");
    serde_json::json!({ "query": q }).to_string()
}

/// Posts a GraphQL body to Linear with Windows' `curl.exe` (blocking). The token goes through a
/// temporary header file, so it never shows in the process list.
pub fn call(token: &str, body: &str) -> Result<String, String> {
    let dir = std::env::temp_dir();
    let header = dir.join(format!("zeus-lin-{}.h", std::process::id()));
    let data = dir.join(format!("zeus-lin-{}.json", std::process::id()));
    std::fs::write(&header, format!("Authorization: {token}\r\nContent-Type: application/json\r\n")).map_err(|e| e.to_string())?;
    std::fs::write(&data, body).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-s", "-m", "20", "-H"]).arg(format!("@{}", header.display())).arg("--data-binary").arg(format!("@{}", data.display())).arg(ENDPOINT);
    zeus_core::no_console_window(&mut cmd);
    let out = cmd.output();
    let _ = std::fs::remove_file(&header);
    let _ = std::fs::remove_file(&data);
    let out = out.map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
