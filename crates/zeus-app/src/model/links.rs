//! Links in plain output (the Salida panel and the terminal): which URL is under a column, so
//! Ctrl+click opens it. `localhost:3000` without a scheme counts too (dev servers print it bare).

/// The URL that covers char column `col` of `line`, if any. `col` counts chars, like terminal cells.
pub fn url_at(line: &str, col: usize) -> Option<String> {
    link_at(line, col).map(|(_, url)| url)
}

/// Like [`url_at`], with the char columns the link takes in `line` (what to underline).
pub fn link_at(line: &str, col: usize) -> Option<(std::ops::Range<usize>, String)> {
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() || is_stop(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && !is_stop(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < chars.len() && !is_stop(chars[end]) {
        end += 1;
    }
    let word: String = chars[start..end].iter().collect();
    // A link starts at its scheme: "(https://x" → "https://x".
    let (offset, written, scheme) = match ["https://", "http://"].iter().find_map(|s| word.find(s)) {
        Some(i) => (word[..i].chars().count(), &word[i..], ""),
        None => {
            let i = ["localhost:", "127.0.0.1:", "0.0.0.0:"].iter().find_map(|h| word.find(h))?;
            (word[..i].chars().count(), &word[i..], "http://")
        }
    };
    let written = written.trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '!', '?']);
    let url = format!("{scheme}{written}");
    let from = start + offset;
    let to = from + written.chars().count();
    // The click must land on the link itself, not on what came before or after it in the same word.
    if col < from || col >= to || url.ends_with("//") || !url.contains("://") {
        return None;
    }
    let host = url.split("://").nth(1).unwrap_or("");
    (!host.is_empty()).then_some((from..to, url))
}

fn is_stop(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|')
}
