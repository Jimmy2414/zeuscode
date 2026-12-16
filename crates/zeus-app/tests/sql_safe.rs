//! 🗄️ SQL seguro: local first, prod by hand.
use std::path::Path;
use zeus_app::model::sql_safe::*;

#[test]
fn only_migrations_apply_locally() {
    let root = Path::new(r"C:\p");
    assert!(is_migration(root, Path::new(r"C:\p\supabase\migrations\20261215_turnos.sql")));
    assert!(!is_migration(root, Path::new(r"C:\p\scripts\fix.sql")));
    assert!(is_sql(Path::new("a.SQL")));
    assert!(!is_sql(Path::new("a.ts")));
}

#[test]
fn prod_copy_has_a_warning_header() {
    let out = prod_copy("turnos.sql", "alter table turnos add column nota text;");
    assert!(out.starts_with("-- ⚠️ PRODUCCIÓN"), "{out}");
    assert!(out.contains("turnos.sql"));
    assert!(out.ends_with("alter table turnos add column nota text;\n"));
}
