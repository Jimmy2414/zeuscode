//! 🛡️ A last look before a message goes to Claude: keys and tokens should not travel in a chat
//! (they end up in Claude Code's history). Juan's rule H-10.

/// What kind of secret the text seems to hold, if any.
pub fn looks_secret(text: &str) -> Option<&'static str> {
    let has_token = |prefix: &str, min: usize| {
        text.match_indices(prefix).any(|(i, _)| text[i + prefix.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').count() >= min)
    };
    if has_token("sk-ant-", 20) {
        return Some("Anthropic");
    }
    if has_token("ghp_", 30) || has_token("github_pat_", 30) || has_token("gho_", 30) {
        return Some("GitHub");
    }
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return Some("clave privada");
    }
    if text.to_uppercase().contains("SERVICE_ROLE") && has_token("eyJ", 20) {
        return Some("Supabase service role");
    }
    if has_token("sk-proj-", 20) || has_token("sk-", 40) {
        return Some("OpenAI");
    }
    let aws = text.match_indices("AKIA").any(|(i, _)| text[i + 4..].chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).count() >= 16);
    if aws {
        return Some("AWS");
    }
    None
}
