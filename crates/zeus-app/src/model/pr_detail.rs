//! The PR of a branch read from `gh pr view --json …`: description, reviews, checks, files and
//! comments, to show it next to the code (🔀 in Git and in Linear).
use crate::model::linear::{parse_pr_list, PrInfo};

pub const DETAIL_FIELDS: &str = "number,title,body,state,isDraft,reviewDecision,headRefName,baseRefName,url,author,reviews,comments,statusCheckRollup,files";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Ok,
    Failed,
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrDetail {
    pub info: PrInfo,
    pub title: String,
    pub body: String,
    pub author: String,
    /// (who, "✓ aprobó" / "✗ pidió cambios" / "💬 comentó", text)
    pub reviews: Vec<(String, String, String)>,
    pub comments: Vec<(String, String)>,
    pub checks: Vec<(String, Check)>,
    /// (path, added lines, removed lines)
    pub files: Vec<(String, u64, u64)>,
    /// Comments on lines of code: (who, "path:line", text). From the API, filled after the rest.
    pub inline: Vec<(String, String, String)>,
}

impl PrDetail {
    /// Comments, reviews with text and comments on the code.
    pub fn comment_count(&self) -> usize {
        self.comments.len() + self.reviews.iter().filter(|r| !r.2.trim().is_empty()).count() + self.inline.len()
    }

    pub fn checks_summary(&self) -> String {
        let n = |c: Check| self.checks.iter().filter(|(_, x)| *x == c).count();
        let mut parts = Vec::new();
        for (icon, c) in [("✓", Check::Ok), ("✗", Check::Failed), ("⏳", Check::Running)] {
            let k = n(c);
            if k > 0 {
                parts.push(format!("{icon} {k}"));
            }
        }
        parts.join(" · ")
    }
}

/// Bots (deploy previews, Linear links, CI): their comments are not feedback.
pub fn is_bot(login: &str) -> bool {
    let l = login.to_lowercase();
    l.ends_with("[bot]") || ["vercel", "linear", "github-actions", "netlify", "codecov", "dependabot", "renovate", "sonarcloud"].contains(&l.as_str())
}

/// Text without HTML tags or comments (`<details>`, `<!-- … -->`).
pub fn strip_html(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = if after.starts_with("<!--") { after.find("-->").map(|e| e + 3) } else { after.find('>').map(|e| e + 1) };
        match end {
            Some(e) => rest = &after[e..],
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

pub fn parse_pr_detail(json: &str) -> Option<PrDetail> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let info = parse_pr_list(&format!("[{v}]")).into_iter().next()?;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    Some(PrDetail {
        title: s(&v["title"]),
        body: s(&v["body"]),
        author: s(&v["author"]["login"]),
        reviews: arr("reviews")
            .iter()
            .filter(|r| !is_bot(r["author"]["login"].as_str().unwrap_or_default()))
            .map(|r| {
                let state = match r["state"].as_str().unwrap_or_default() {
                    "APPROVED" => "✓ aprobó",
                    "CHANGES_REQUESTED" => "✗ pidió cambios",
                    "DISMISSED" => "— descartado",
                    _ => "💬 comentó",
                };
                (s(&r["author"]["login"]), state.to_string(), strip_html(&s(&r["body"])))
            })
            .collect(),
        comments: arr("comments")
            .iter()
            .filter(|c| !is_bot(c["author"]["login"].as_str().unwrap_or_default()))
            .map(|c| (s(&c["author"]["login"]), strip_html(&s(&c["body"]))))
            .filter(|c| !c.1.is_empty())
            .collect(),
        checks: arr("statusCheckRollup")
            .iter()
            .map(|c| {
                let name = c["name"].as_str().or_else(|| c["context"].as_str()).unwrap_or("check").to_string();
                let result = c["conclusion"].as_str().or_else(|| c["state"].as_str()).unwrap_or_default();
                let check = match result {
                    "SUCCESS" | "NEUTRAL" | "SKIPPED" => Check::Ok,
                    "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => Check::Failed,
                    _ => Check::Running,
                };
                (name, check)
            })
            .collect(),
        files: arr("files").iter().map(|f| (s(&f["path"]), f["additions"].as_u64().unwrap_or(0), f["deletions"].as_u64().unwrap_or(0))).collect(),
        inline: Vec::new(),
        info,
    })
}

/// The Git panel button: the state in words ("🔀 PR abierto · aprobado").
pub fn git_label(i: &PrInfo) -> String {
    let state = match i.state.as_str() {
        "OPEN" if i.draft => "borrador",
        "OPEN" => "abierto",
        "MERGED" => "mergeado",
        "CLOSED" => "cerrado",
        _ => "?",
    };
    let review = match (i.state.as_str(), i.review.as_str()) {
        ("OPEN", "APPROVED") => " · aprobado",
        ("OPEN", "CHANGES_REQUESTED") => " · piden cambios",
        _ => "",
    };
    if i.draft && i.state == "OPEN" {
        return "🔀 PR borrador".into();
    }
    format!("🔀 PR {state}{review}")
}

/// `gh api repos/{owner}/{repo}/pulls/N/comments`: (who, "path:line", text).
pub fn parse_inline_comments(json: &str) -> Vec<(String, String, String)> {
    let Ok(serde_json::Value::Array(a)) = serde_json::from_str::<serde_json::Value>(json.trim()) else { return Vec::new() };
    a.iter()
        .filter(|c| !is_bot(c["user"]["login"].as_str().unwrap_or_default()) && c["user"]["type"].as_str() != Some("Bot"))
        .map(|c| {
            let line = c["line"].as_u64().or_else(|| c["original_line"].as_u64()).map(|l| format!(":{l}")).unwrap_or_default();
            (c["user"]["login"].as_str().unwrap_or_default().to_string(), format!("{}{line}", c["path"].as_str().unwrap_or_default()), strip_html(c["body"].as_str().unwrap_or_default()))
        })
        .collect()
}

/// "📋 Pedir review": a message ready to paste in Slack or WhatsApp.
pub fn review_request_message(d: &PrDetail) -> String {
    format!("¡Hola! ¿Me podrán revisar este PR? 🙏\n\n#{} {}\n{} → {}\n{}", d.info.number, d.title, d.info.head, d.info.base, d.info.url)
}

/// "🧠 Resolver con IA": what the new chat gets to read the PR's comments and fix them.
pub fn resolve_comments_prompt(d: &PrDetail) -> String {
    let n = d.info.number;
    format!(
        "Resolvé los comentarios del PR #{n} ({}), rama {}.\n\n\
         1. Leelos con `gh pr view {n} --comments` y los comentarios en el código con `gh api repos/{{owner}}/{{repo}}/pulls/{n}/comments`.\n\
         2. Para cada uno: decime qué pide y si estás de acuerdo; si es razonable, arreglalo en el código de esta rama.\n\
         3. Al final, un resumen: qué resolviste, qué no y por qué.\n\n\
         No hagas push, ni commits, ni respondas en GitHub sin preguntarme antes.",
        d.title, d.info.head
    )
}
