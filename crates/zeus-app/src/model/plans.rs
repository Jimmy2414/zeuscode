//! 📋 Planes: the superpowers plans of a project (`docs/superpowers/plans/*.md`) read as a
//! checklist: title, tasks (`### Task …`) and their `- [ ]` / `- [x]` steps.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanTask {
    pub title: String,
    pub checked: usize,
    pub total: usize,
}

impl PlanTask {
    pub fn done(&self) -> bool {
        self.total > 0 && self.checked == self.total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub path: PathBuf,
    pub title: String,
    pub tasks: Vec<PlanTask>,
    /// Checkboxes outside any task.
    loose: (usize, usize),
}

impl Plan {
    /// (checked, total) over every checkbox of the plan.
    pub fn progress(&self) -> (usize, usize) {
        self.tasks.iter().fold(self.loose, |(c, t), task| (c + task.checked, t + task.total))
    }

    /// The index of the first task not done.
    pub fn next_task(&self) -> Option<usize> {
        self.tasks.iter().position(|t| !t.done())
    }
}

pub fn parse_plan(text: &str) -> Plan {
    let mut title = String::new();
    let mut tasks: Vec<PlanTask> = Vec::new();
    let mut loose = (0, 0);
    for line in text.lines() {
        let l = line.trim_start();
        if title.is_empty() {
            if let Some(t) = l.strip_prefix("# ") {
                title = t.trim().to_string();
                continue;
            }
        }
        if let Some(t) = l.strip_prefix("### ") {
            tasks.push(PlanTask { title: t.trim().to_string(), checked: 0, total: 0 });
            continue;
        }
        let checked = l.starts_with("- [x]") || l.starts_with("- [X]");
        if checked || l.starts_with("- [ ]") {
            let slot = match tasks.last_mut() {
                Some(t) => (&mut t.checked, &mut t.total),
                None => (&mut loose.0, &mut loose.1),
            };
            *slot.1 += 1;
            if checked {
                *slot.0 += 1;
            }
        }
    }
    Plan { path: PathBuf::new(), title, tasks, loose }
}

/// Every plan of the project, newest file name first (they start with the date).
pub fn load_plans(root: &Path) -> Vec<Plan> {
    load_plans_in(root, None)
}

/// The plans of `chosen` (relative to the project) or, without one, of the usual folders.
pub fn load_plans_in(root: &Path, chosen: Option<&str>) -> Vec<Plan> {
    let Some(rel) = crate::model::project_config::find_plans_dir(root, chosen) else { return Vec::new() };
    let dir = root.join(rel);
    let Ok(read) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<Plan> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            let mut plan = parse_plan(&text);
            if plan.title.is_empty() {
                plan.title = p.file_stem()?.to_string_lossy().into_owned();
            }
            plan.path = p;
            Some(plan)
        })
        .collect();
    out.sort_by(|a, b| b.path.file_name().cmp(&a.path.file_name()));
    out
}
