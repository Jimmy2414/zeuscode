#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileState {
    Modified,
    Added,
    Deleted,
    Renamed { from: String },
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub staged: bool,
    pub state: FileState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoStatus {
    pub branch: Option<String>,
    /// e.g. `origin/main`; `None` when the branch was never pushed.
    pub upstream: Option<String>,
    /// The repo has no commits yet.
    pub unborn: bool,
    pub ahead: u32,
    pub behind: u32,
    pub changes: Vec<FileChange>,
}

/// Everything after the first `n` space-separated fields (paths may contain spaces).
fn after_fields(line: &str, n: usize) -> Option<&str> {
    let mut rest = line;
    for _ in 0..n {
        rest = rest.split_once(' ')?.1;
    }
    Some(rest)
}

fn state_for(code: char) -> FileState {
    match code {
        'A' => FileState::Added,
        'D' => FileState::Deleted,
        _ => FileState::Modified,
    }
}

fn parse_entry(line: &str, renamed_from: Option<&str>) -> Option<FileChange> {
    let kind = line.chars().next()?;
    let xy: Vec<char> = line.chars().skip(2).take(2).collect();
    if xy.len() < 2 {
        return None;
    }
    let (x, y) = (xy[0], xy[1]);
    let staged = x != '.';
    let code = if staged { x } else { y };
    match kind {
        '1' => after_fields(line, 8).map(|p| FileChange { path: p.to_string(), staged, state: state_for(code) }),
        '2' => {
            let rest = after_fields(line, 9)?;
            let (path, from) = match renamed_from {
                Some(from) => (rest, from),
                None => rest.split_once('\t')?,
            };
            Some(FileChange { path: path.to_string(), staged, state: FileState::Renamed { from: from.to_string() } })
        }
        'u' => after_fields(line, 10).map(|p| FileChange { path: p.to_string(), staged: false, state: FileState::Conflicted }),
        _ => None,
    }
}

/// Parses `git status --porcelain=v2 --branch`, newline-separated or with `-z` (NUL-separated,
/// where a rename's original path is the next record).
pub fn parse_status_v2(out: &str) -> RepoStatus {
    let nul = out.contains('\0');
    let records: Vec<&str> = if nul {
        out.split('\0').collect()
    } else {
        out.lines().map(|l| l.trim_end_matches('\r')).collect()
    };
    let mut st = RepoStatus::default();
    let mut i = 0;
    while i < records.len() {
        let line = records[i];
        i += 1;
        if let Some(head) = line.strip_prefix("# branch.head ") {
            st.branch = (head != "(detached)").then(|| head.to_string());
        } else if let Some(up) = line.strip_prefix("# branch.upstream ") {
            st.upstream = Some(up.to_string());
        } else if line == "# branch.oid (initial)" {
            st.unborn = true;
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            for part in ab.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    st.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    st.behind = n.parse().unwrap_or(0);
                }
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            st.changes.push(FileChange { path: path.to_string(), staged: false, state: FileState::Untracked });
        } else if nul && line.starts_with("2 ") {
            let from = records.get(i).copied();
            i += 1;
            st.changes.extend(parse_entry(line, from));
        } else {
            st.changes.extend(parse_entry(line, None));
        }
    }
    st
}
