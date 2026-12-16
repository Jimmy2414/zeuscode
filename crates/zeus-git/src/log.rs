/// One commit of `git log --format=%h%x1f%an%x1f%ar%x1f%s%x1e`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub author: String,
    /// As git printed it: `%at` (Unix seconds) from `log`, so the UI can say it in the user's language.
    pub when: String,
    pub subject: String,
}

/// Fields are split by 0x1F and records by 0x1E, so subjects may contain anything else.
pub fn parse_log(raw: &str) -> Vec<Commit> {
    raw.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches(['\r', '\n']);
            let mut f = rec.split('\x1f');
            let hash = f.next()?.trim();
            if hash.is_empty() {
                return None;
            }
            Some(Commit {
                hash: hash.to_string(),
                author: f.next().unwrap_or("").to_string(),
                when: f.next().unwrap_or("").to_string(),
                subject: f.next().unwrap_or("").trim_end_matches(['\r', '\n']).to_string(),
            })
        })
        .collect()
}

/// One file changed by a commit; binary files count 0/0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFile {
    pub path: String,
    /// The path before a rename ('R'), so the diff pairs both sides.
    pub old_path: Option<String>,
    /// 'A' added, 'M' modified, 'D' deleted, 'R' renamed.
    pub status: char,
    pub added: u32,
    pub removed: u32,
}

/// What a commit did: full message (subject + body, where people say what it fixes) and its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetail {
    pub hash: String,
    pub author: String,
    pub when: String,
    pub message: String,
    pub files: Vec<CommitFile>,
}

/// `git show --format= --numstat -z -M`: `added\tremoved\tpath\0`, or for a rename `added\tremoved\t\0old\0new\0`.
pub fn parse_numstat(raw: &str) -> Vec<CommitFile> {
    let mut out = Vec::new();
    let mut it = raw.split('\0');
    while let Some(rec) = it.next() {
        let rec = rec.trim_start_matches(['\r', '\n']);
        if rec.is_empty() {
            continue;
        }
        let mut f = rec.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (f.next(), f.next(), f.next()) else { continue };
        let (path, old_path, status) = if path.is_empty() {
            let old = it.next().map(str::to_string);
            (it.next().unwrap_or("").to_string(), old, 'R')
        } else {
            (path.to_string(), None, 'M')
        };
        out.push(CommitFile { path, old_path, status, added: a.parse().unwrap_or(0), removed: r.parse().unwrap_or(0) });
    }
    out
}

/// `git show --format= --name-status -z -M`: `X\0path\0`, or `R100\0old\0new\0`. Sets each file's letter.
pub fn apply_name_status(files: &mut [CommitFile], raw: &str) {
    let mut it = raw.split('\0');
    while let Some(code) = it.next() {
        let code = code.trim_start_matches(['\r', '\n']);
        let Some(letter) = code.chars().next() else { continue };
        let (old, path) = if matches!(letter, 'R' | 'C') {
            let old = it.next();
            (old, it.next())
        } else {
            (None, it.next())
        };
        let Some(path) = path else { break };
        if let Some(f) = files.iter_mut().find(|f| f.path == path) {
            f.status = if letter == 'C' { 'A' } else { letter };
            if letter == 'R' {
                f.old_path = old.map(str::to_string);
            } else {
                f.old_path = None;
            }
        }
    }
}
