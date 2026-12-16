//! 2-D · The bug flow: from an error (or a line that "does not do what I expect") to an explanation
//! in the code and 2–3 options to choose from. What gets written depends on the chat's mode.

/// The lines around `line` (1-based), numbered, with `>` on the line itself.
pub fn snippet(text: &str, line: u32, around: u32) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = line.saturating_sub(around).max(1);
    let last = (line + around).min(lines.len() as u32);
    (first..=last)
        .map(|n| format!("{}{n:>3} | {}", if n == line { ">" } else { " " }, lines[(n - 1) as usize]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The request for Claude: what fails, where, and the answer's shape (the mode's rules travel apart).
pub fn bug_prompt(file: &str, line: u32, error: Option<&str>, snippet: &str) -> String {
    let what = match error {
        Some(e) => format!("Tengo este error en {file}:{line}:\n\n{e}"),
        None => format!("La línea {file}:{line} no hace lo que espero."),
    };
    format!(
        "{what}\n\nEl código alrededor:\n```\n{snippet}\n```\n\nRespondé con este formato:\n\
         ## Por qué falla\nUna o dos oraciones claras, nombrando los valores o el flujo que lo causan.\n\
         ## Opciones\n2 o 3 opciones, cada una con un título en su propia línea como \"**Opción A — …**\" y sus pros y contras para este caso.\n\n\
         Esperá a que elija una opción antes de cambiar código."
    )
}

/// The first sentence of the "Por qué falla" section (at most 120 characters), for the note next
/// to the line.
pub fn why_summary(answer: &str) -> Option<String> {
    let start = answer.find("Por qué falla")?;
    let body = answer[start..].lines().skip(1).map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let end = body.char_indices().find(|(i, c)| *c == '.' && body[i + 1..].starts_with([' ', '\n']) ).map(|(i, _)| i + 1).unwrap_or(body.len());
    let first = body[..end].trim();
    Some(if first.chars().count() > 120 { format!("{}…", first.chars().take(119).collect::<String>()) } else { first.to_string() })
}
