//! 2-C · The three AI modes: 🎓 Pistas (the AI teaches, it never writes the solution), 🧭 Guiado
//! (2–3 options, you choose, it writes that one) and ⚡ Directo (it does everything, you review).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AiMode {
    Pistas,
    Guiado,
    #[default]
    Directo,
}

impl AiMode {
    pub const ALL: [AiMode; 3] = [AiMode::Pistas, AiMode::Guiado, AiMode::Directo];

    pub fn id(self) -> &'static str {
        match self {
            AiMode::Pistas => "pistas",
            AiMode::Guiado => "guiado",
            AiMode::Directo => "directo",
        }
    }

    pub fn from_id(id: &str) -> Option<AiMode> {
        AiMode::ALL.into_iter().find(|m| m.id() == id)
    }

    pub fn icon(self) -> &'static str {
        match self {
            AiMode::Pistas => "🎓",
            AiMode::Guiado => "🧭",
            AiMode::Directo => "⚡",
        }
    }

    /// Claude Code's own session mode: in Pistas its "plan" mode, which cannot edit files; in Directo
    /// "auto", like Claude Code's terminal: it runs what is safe without asking (edits, `git commit`,
    /// tests) and asks only for risky things; where auto is off the client falls back to "acceptEdits".
    pub fn acp_mode(self) -> &'static str {
        match self {
            AiMode::Pistas => "plan",
            AiMode::Guiado => "default",
            AiMode::Directo => "auto",
        }
    }
}

/// The rules sent before each message (Directo sends none).
pub fn instructions(mode: AiMode) -> Option<&'static str> {
    match mode {
        AiMode::Pistas => Some(
            "[Modo 🎓 Pistas de ZeusCode] Estás enseñando. NO escribas la solución ni el código que \
             resuelve el problema, ni completo ni casi completo. Explicá el concepto, hacé preguntas \
             que lleven a la persona a descubrirlo y dá pistas graduadas: una sola por respuesta, \
             empezando por la más general (pista 1) y volviéndote más concreta solo si te piden otra. \
             Podés mostrar ejemplos chicos de una idea, pero nunca el código del problema. No edites archivos.",
        ),
        AiMode::Guiado => Some(
            "[Modo 🧭 Guiado de ZeusCode] Antes de escribir código, proponé 2 o 3 opciones para resolverlo, \
             cada una con un título que empiece en su propia línea como \"**Opción A — …**\", \"**Opción B — …**\" \
             y sus pros y contras para este caso. Después esperá a que la persona elija. Recién cuando diga \
             qué opción quiere, escribí esa opción.",
        ),
        AiMode::Directo => None,
    }
}

/// The options (A, B, C…) an answer offers: lines that start with "Opción X" (markdown marks allowed).
pub fn options_in(text: &str) -> Vec<char> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim_start().trim_start_matches(['#', '*', '_', ' ', '-']);
        let Some(rest) = l.strip_prefix("Opción ").or_else(|| l.strip_prefix("Opcion ")) else { continue };
        let Some(c) = rest.chars().next().filter(|c| c.is_ascii_uppercase()) else { continue };
        let next = rest.chars().nth(1);
        if next.is_none_or(|n| !n.is_alphanumeric()) && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}
