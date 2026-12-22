//! Conflict markers in a file (`<<<<<<<`, `|||||||`, `=======`, `>>>>>>>`): read them into blocks,
//! and write the file back with the side the user chose for each block.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The lines between `<<<<<<<` and `=======` (or `|||||||`), each with its line ending.
    pub ours: String,
    /// The common version (`|||||||`, only with `merge.conflictStyle = diff3`/`zdiff3`).
    pub base: Option<String>,
    pub theirs: String,
    /// What git wrote after `<<<<<<< ` and `>>>>>>> ` (`HEAD`, `origin/main`, `abc123 (msg)`).
    pub ours_label: String,
    pub base_label: String,
    pub theirs_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Common(String),
    Conflict(Conflict),
}

/// What to keep of one block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    /// Ours, then theirs.
    Both,
    /// Theirs, then ours.
    BothTheirsFirst,
    /// Text the user wrote.
    Custom(String),
}

fn marker<'a>(line: &'a str, m: &str) -> Option<&'a str> {
    let body = line.trim_end_matches(['\n', '\r']);
    let rest = body.strip_prefix(m)?;
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(' ').map(str::trim)
    }
}

fn is_separator(line: &str) -> bool {
    line.trim_end_matches(['\n', '\r']) == "======="
}

/// The file in order: common text and conflict blocks. A block without its closing `>>>>>>>`
/// stays as common text (never lose a line).
pub fn parse_conflicts(text: &str) -> Vec<Segment> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out: Vec<Segment> = Vec::new();
    let mut common = String::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(ours_label) = marker(lines[i], "<<<<<<<") else {
            common.push_str(lines[i]);
            i += 1;
            continue;
        };
        // Look for the rest of the block; if it is broken, keep the line as text.
        let mut j = i + 1;
        let (mut ours, mut base, mut theirs) = (String::new(), None::<String>, String::new());
        let mut base_label = String::new();
        let mut part = 0; // 0 ours, 1 base, 2 theirs
        let mut end = None;
        while j < lines.len() {
            let l = lines[j];
            if part == 0 && marker(l, "|||||||").is_some() {
                base_label = marker(l, "|||||||").unwrap_or("").to_string();
                base = Some(String::new());
                part = 1;
            } else if part < 2 && is_separator(l) {
                part = 2;
            } else if part == 2 && marker(l, ">>>>>>>").is_some() {
                end = Some((j, marker(l, ">>>>>>>").unwrap_or("").to_string()));
                break;
            } else if marker(l, "<<<<<<<").is_some() {
                break;
            } else {
                match part {
                    0 => ours.push_str(l),
                    1 => base.get_or_insert_with(String::new).push_str(l),
                    _ => theirs.push_str(l),
                }
            }
            j += 1;
        }
        match end {
            Some((j, theirs_label)) => {
                if !common.is_empty() {
                    out.push(Segment::Common(std::mem::take(&mut common)));
                }
                out.push(Segment::Conflict(Conflict { ours, base, theirs, ours_label: ours_label.to_string(), base_label, theirs_label }));
                i = j + 1;
            }
            None => {
                common.push_str(lines[i]);
                i += 1;
            }
        }
    }
    if !common.is_empty() {
        out.push(Segment::Common(common));
    }
    out
}

/// How many conflict blocks the text has.
pub fn conflict_count(text: &str) -> usize {
    parse_conflicts(text).iter().filter(|s| matches!(s, Segment::Conflict(_))).count()
}

fn eol_of(segments: &[Segment]) -> &'static str {
    let crlf = segments.iter().any(|s| match s {
        Segment::Common(t) => t.contains("\r\n"),
        Segment::Conflict(c) => c.ours.contains("\r\n") || c.theirs.contains("\r\n"),
    });
    if crlf {
        "\r\n"
    } else {
        "\n"
    }
}

/// Joins two pieces so the first one's last line keeps its line ending.
fn join(a: &str, b: &str, eol: &str) -> String {
    if a.is_empty() || a.ends_with('\n') {
        format!("{a}{b}")
    } else {
        format!("{a}{eol}{b}")
    }
}

fn label_line(m: &str, label: &str, eol: &str) -> String {
    if label.is_empty() {
        format!("{m}{eol}")
    } else {
        format!("{m} {label}{eol}")
    }
}

/// The block written back with its markers (for blocks still without a choice).
fn with_markers(c: &Conflict, eol: &str) -> String {
    let mut s = label_line("<<<<<<<", &c.ours_label, eol);
    s = join(&s, &c.ours, eol);
    if let Some(b) = &c.base {
        s = join(&s, &label_line("|||||||", &c.base_label, eol), eol);
        s = join(&s, b, eol);
    }
    s = join(&s, &format!("======={eol}"), eol);
    s = join(&s, &c.theirs, eol);
    join(&s, &label_line(">>>>>>>", &c.theirs_label, eol), eol)
}

/// The file text with each block replaced by its choice (`choices[k]` is for the k-th block);
/// blocks without a choice keep their markers.
pub fn render(segments: &[Segment], choices: &[Option<Choice>]) -> String {
    let eol = eol_of(segments);
    let mut out = String::new();
    let mut k = 0;
    for s in segments {
        match s {
            Segment::Common(t) => out.push_str(t),
            Segment::Conflict(c) => {
                let piece = match choices.get(k).cloned().flatten() {
                    Some(Choice::Ours) => c.ours.clone(),
                    Some(Choice::Theirs) => c.theirs.clone(),
                    Some(Choice::Both) => join(&c.ours, &c.theirs, eol),
                    Some(Choice::BothTheirsFirst) => join(&c.theirs, &c.ours, eol),
                    // Hand-written text keeps the block's last line break, so it never glues to the next line.
                    Some(Choice::Custom(t)) if !t.is_empty() && !t.ends_with('\n') && (c.ours.ends_with('\n') || c.theirs.ends_with('\n')) => format!("{t}{eol}"),
                    Some(Choice::Custom(t)) => t,
                    None => with_markers(c, eol),
                };
                out.push_str(&piece);
                k += 1;
            }
        }
    }
    out
}
