#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Meta,
    Hunk,
    Context,
    Added,
    Removed,
}

/// One line of a unified diff, with its line numbers in the old and new file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
}

/// `@@ -3,2 +3,3 @@` → (3, 3).
fn hunk_starts(line: &str) -> Option<(u32, u32)> {
    let mut parts = line.split(' ');
    parts.next()?;
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let first = |s: &str| s.split(',').next().and_then(|n| n.parse().ok());
    Some((first(old)?, first(new)?))
}

pub fn parse_diff(raw: &str) -> Vec<DiffLine> {
    let mut out = Vec::new();
    let (mut old, mut new) = (0u32, 0u32);
    let mut in_hunk = false;
    for line in raw.lines() {
        let line = line.trim_end_matches('\r');
        let (kind, text, o, n) = if line.starts_with("@@") {
            if let Some((a, b)) = hunk_starts(line) {
                old = a;
                new = b;
                in_hunk = true;
            }
            (DiffKind::Hunk, line, None, None)
        } else if line.starts_with("diff --git") {
            in_hunk = false;
            (DiffKind::Meta, line, None, None)
        } else if !in_hunk || line.starts_with('\\') {
            (DiffKind::Meta, line, None, None)
        } else if let Some(t) = line.strip_prefix('+') {
            new += 1;
            (DiffKind::Added, t, None, Some(new - 1))
        } else if let Some(t) = line.strip_prefix('-') {
            old += 1;
            (DiffKind::Removed, t, Some(old - 1), None)
        } else {
            let t = line.strip_prefix(' ').unwrap_or(line);
            old += 1;
            new += 1;
            (DiffKind::Context, t, Some(old - 1), Some(new - 1))
        };
        out.push(DiffLine { kind, text: text.to_string(), old_no: o, new_no: n });
    }
    out
}
