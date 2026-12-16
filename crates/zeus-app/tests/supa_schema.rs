//! 🗄️ The Supabase schema read from the migrations (no database connection).
use zeus_app::model::supa_schema::*;

const M1: &str = r#"
create table if not exists public.turnos (
  id uuid primary key default gen_random_uuid(),
  negocio_id uuid not null references public.negocios(id),
  fecha timestamptz not null,
  nota text
);
alter table public.turnos enable row level security;
create policy "turnos del negocio" on public.turnos for select using (true);
grant select, insert on public.turnos to anon, authenticated;

CREATE TABLE negocios (id uuid PRIMARY KEY, nombre text NOT NULL);
"#;

const M2: &str = "alter table public.turnos add column precio numeric(10,2);\ndrop table if exists viejos;\n";

#[test]
fn tables_columns_rls_policies_grants() {
    let s = parse_schema(&[M1, M2]);
    let t = s.iter().find(|t| t.name == "turnos").unwrap();
    assert_eq!(t.columns.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["id", "negocio_id", "fecha", "nota", "precio"]);
    assert_eq!(t.columns[0].1, "uuid");
    assert_eq!(t.columns[4].1, "numeric(10,2)");
    assert!(t.rls);
    assert_eq!(t.policies, vec!["turnos del negocio".to_string()]);
    assert!(t.granted);
    let n = s.iter().find(|t| t.name == "negocios").unwrap();
    assert!(!n.rls && !n.granted);
    assert_eq!(n.columns.len(), 2);
}

#[test]
fn warnings_for_missing_rls_and_grant() {
    let s = parse_schema(&[M1]);
    let w = warnings(&s);
    assert!(w.iter().any(|x| x.contains("negocios") && x.contains("RLS")), "{w:?}");
    assert!(w.iter().any(|x| x.contains("negocios") && x.contains("GRANT")), "{w:?}");
    assert!(!w.iter().any(|x| x.contains("turnos")), "{w:?}");
}

#[test]
fn dropped_tables_disappear() {
    let s = parse_schema(&["create table viejos (id int);", M2]);
    assert!(s.iter().all(|t| t.name != "viejos"));
}

#[test]
fn migration_file_name() {
    assert_eq!(migration_name("20261216093000", "Agregar precio a turnos"), "20261216093000_agregar_precio_a_turnos.sql");
}
