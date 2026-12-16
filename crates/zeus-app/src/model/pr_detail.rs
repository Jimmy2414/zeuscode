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
}

impl PrDetail {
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
            .map(|r| {
                let state = match r["state"].as_str().unwrap_or_default() {
                    "APPROVED" => "✓ aprobó",
                    "CHANGES_REQUESTED" => "✗ pidió cambios",
                    "DISMISSED" => "— descartado",
                    _ => "💬 comentó",
                };
                (s(&r["author"]["login"]), state.to_string(), s(&r["body"]))
            })
            .collect(),
        comments: arr("comments").iter().map(|c| (s(&c["author"]["login"]), s(&c["body"]))).collect(),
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
        info,
    })
}
