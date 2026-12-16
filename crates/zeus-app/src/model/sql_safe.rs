//! 🗄️ SQL seguro: a migration is tried on the local Supabase first; for production ZeusCode only
//! copies the SQL with a warning, and Juan runs it himself in the SQL Editor (rules H-05, H-26).
use std::path::Path;

pub fn is_sql(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sql"))
}

/// A file in `<root>\supabase\migrations`: `supabase migration up --local` applies it.
pub fn is_migration(root: &Path, path: &Path) -> bool {
    let dir = root.join("supabase").join("migrations");
    is_sql(path) && path.parent().is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&dir.to_string_lossy()))
}

/// The SQL to paste in production, with a header that says what it is.
pub fn prod_copy(file: &str, sql: &str) -> String {
    format!("-- ⚠️ PRODUCCIÓN · {file}\n-- Probado en local antes. Revisalo y corrélo a mano en el SQL Editor.\n\n{}\n", sql.trim_end())
}
