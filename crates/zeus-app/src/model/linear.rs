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
    pub description: String,
    /// Pull requests linked to the issue (GitHub attachments).
    pub prs: Vec<String>,
}

/// A team and its projects, for the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    pub id: String,
    pub key: String,
    pub name: String,
    pub projects: Vec<(String, String)>,
}

const ISSUE_FIELDS: &str = "id identifier title description branchName url state { name type } team { states(filter: { type: { eq: \"started\" } }) { nodes { id } } } attachments { nodes { url title sourceType } }";

/// Open issues, optionally only one team / project. By default backlog, to do and in progress;
/// `show_review` adds the started ones in review.
pub fn issues_query_for(team: Option<&str>, project: Option<&str>, show_review: bool) -> String {
    let mut filter = String::from("assignee: { isMe: { eq: true } }, state: { type: { in: [\"backlog\", \"unstarted\", \"started\"] } }");
    if let Some(t) = team {
        filter.push_str(&format!(", team: {{ id: {{ eq: \"{t}\" }} }}"));
    }
    if let Some(p) = project {
        filter.push_str(&format!(", project: {{ id: {{ eq: \"{p}\" }} }}"));
    }
    let _ = show_review; // review states are filtered on our side by name (they are "started" in Linear)
    let q = format!("query {{ issues(first: 100, filter: {{ {filter} }}) {{ nodes {{ {ISSUE_FIELDS} }} }} }}");
    serde_json::json!({ "query": q }).to_string()
}

/// "In Review", "Code review"…: started in Linear, but the work is done.
pub fn is_review_state(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("review") || n.contains("revisión") || n.contains("revision") || n.contains("qa")
}

/// Teams and their projects.
pub fn teams_query() -> String {
    serde_json::json!({ "query": "query { teams { nodes { id key name projects(first: 100) { nodes { id name } } } } }" }).to_string()
}

pub fn parse_teams(json: &str) -> Result<Vec<Team>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if let Some(msg) = v["errors"][0]["message"].as_str() {
        return Err(msg.to_string());
    }
    Ok(v["data"]["teams"]["nodes"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| Team {
                    id: t["id"].as_str().unwrap_or_default().to_string(),
                    key: t["key"].as_str().unwrap_or_default().to_string(),
                    name: t["name"].as_str().unwrap_or_default().to_string(),
                    projects: t["projects"]["nodes"].as_array().map(|p| p.iter().map(|x| (x["id"].as_str().unwrap_or_default().to_string(), x["name"].as_str().unwrap_or_default().to_string())).collect()).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Local and remote branches that carry the issue key (`fix/dev-4136`, `feature/dev-4136-agenda`),
/// remotes without their `origin/` and without repeats. `dev-41360` does not count as `dev-4136`.
pub fn branches_for_issue(key: &str, local: &[String], remote: &[String]) -> Vec<String> {
    let k = key.to_lowercase();
    let has_key = |b: &str| {
        let low = b.to_lowercase();
        low.match_indices(&k).any(|(i, _)| {
            let before = low[..i].chars().last();
            let after = low[i + k.len()..].chars().next();
            before.is_none_or(|c| !c.is_ascii_alphanumeric()) && after.is_none_or(|c| !c.is_ascii_digit())
        })
    };
    let mut out: Vec<String> = Vec::new();
    for b in local.iter().cloned().chain(remote.iter().map(|r| r.split_once('/').map(|(_, n)| n.to_string()).unwrap_or_else(|| r.clone()))) {
        if has_key(&b) && !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

/// `gh pr view --json number,state,isDraft,reviewDecision,baseRefName,headRefName` as one readable line.
pub fn parse_pr_status(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let n = v["number"].as_u64()?;
    let base = v["baseRefName"].as_str().unwrap_or_default();
    let state = match v["state"].as_str()? {
        "OPEN" if v["isDraft"].as_bool() == Some(true) => "borrador",
        "OPEN" => "abierto",
        "MERGED" => "mergeado",
        "CLOSED" => "cerrado",
        _ => "?",
    };
    let review = match v["reviewDecision"].as_str().unwrap_or_default() {
        "APPROVED" => " · aprobado",
        "CHANGES_REQUESTED" => " · piden cambios",
        "REVIEW_REQUIRED" => " · esperando review",
        _ => "",
    };
    let head = v["headRefName"].as_str().filter(|h| !h.is_empty()).map(|h| format!(" {h}")).unwrap_or_default();
    Some(format!("PR #{n}{head} → {base} · {state}{review}"))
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
    let nodes = v["data"]["issues"]["nodes"].as_array().or_else(|| v["data"]["viewer"]["assignedIssues"]["nodes"].as_array()).ok_or("respuesta inesperada de Linear")?;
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
                description: s("description"),
                prs: n["attachments"]["nodes"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x["url"].as_str()).filter(|u| u.contains("/pull/")).map(str::to_string).collect())
                    .unwrap_or_default(),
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
