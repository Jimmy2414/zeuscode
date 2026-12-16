//! 🗄️ Supabase without touching any database: the schema as the migrations in
//! `supabase/migrations` build it (tables, columns, RLS, policies, grants), plus the warnings of
//! Juan's rules (RLS on every table; GRANT to anon/authenticated, H-02).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    /// (column, type)
    pub columns: Vec<(String, String)>,
    pub rls: bool,
    pub policies: Vec<String>,
    /// Some `grant … to anon/authenticated` names it.
    pub granted: bool,
}

/// `public.turnos` / `"turnos"` → `turnos`.
fn table_name(raw: &str) -> String {
    raw.trim().trim_end_matches([';', '(']).rsplit('.').next().unwrap_or(raw).trim_matches('"').to_lowercase()
}

/// Splits on commas that are not inside parentheses.
fn top_level_split(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out
}

const NOT_COLUMNS: &[&str] = &["primary", "constraint", "unique", "foreign", "check", "exclude"];

fn column(def: &str) -> Option<(String, String)> {
    let mut words = def.split_whitespace();
    let name = words.next()?.trim_matches('"').to_lowercase();
    if NOT_COLUMNS.contains(&name.as_str()) {
        return None;
    }
    let ty = words.next()?.to_lowercase();
    Some((name, ty))
}

/// The schema after running `migrations` in order.
pub fn parse_schema(migrations: &[&str]) -> Vec<Table> {
    let mut tables: Vec<Table> = Vec::new();
    for sql in migrations {
        // Statements end with ';' (comments dropped first).
        let clean: String = sql.lines().map(|l| l.split("--").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
        for stmt in clean.split(';') {
            let s = stmt.trim();
            let low = s.to_lowercase();
            let words: Vec<&str> = low.split_whitespace().collect();
            if words.len() < 3 {
                continue;
            }
            if low.starts_with("create table") {
                let after = low.trim_start_matches("create table").trim_start().trim_start_matches("if not exists").trim_start();
                let Some(open) = after.find('(') else { continue };
                let name = table_name(&after[..open]);
                let Some(close) = s.rfind(')') else { continue };
                let body_start = s.len() - after.len() + open + 1;
                let body = &s[body_start.min(close)..close];
                let columns = top_level_split(body).iter().filter_map(|d| column(d.trim())).collect();
                tables.retain(|t| t.name != name);
                tables.push(Table { name, columns, rls: false, policies: Vec::new(), granted: false });
            } else if low.starts_with("drop table") {
                let rest = low.trim_start_matches("drop table").trim_start().trim_start_matches("if exists");
                let name = table_name(rest.split_whitespace().next().unwrap_or(""));
                tables.retain(|t| t.name != name);
            } else if low.starts_with("alter table") {
                let rest: Vec<&str> = low.trim_start_matches("alter table").split_whitespace().filter(|w| *w != "only" && *w != "if" && *w != "exists").collect();
                let Some(name) = rest.first().map(|n| table_name(n)) else { continue };
                let Some(t) = tables.iter_mut().find(|t| t.name == name) else { continue };
                if low.contains("enable row level security") {
                    t.rls = true;
                } else if low.contains("disable row level security") {
                    t.rls = false;
                } else if let Some(i) = low.find("add column") {
                    let def = s[i + "add column".len()..].trim().trim_start_matches("if not exists").trim_start_matches("IF NOT EXISTS").trim();
                    if let Some(c) = column(def) {
                        t.columns.push(c);
                    }
                } else if let Some(i) = low.find("drop column") {
                    let col = low[i + "drop column".len()..].split_whitespace().find(|w| *w != "if" && *w != "exists").unwrap_or("").trim_matches('"').to_string();
                    t.columns.retain(|c| c.0 != col);
                }
            } else if low.starts_with("create policy") {
                let name = s.split('"').nth(1).map(str::to_string).unwrap_or_else(|| words.get(2).unwrap_or(&"").to_string());
                if let Some(i) = words.iter().position(|w| *w == "on") {
                    let tname = table_name(words.get(i + 1).unwrap_or(&""));
                    if let Some(t) = tables.iter_mut().find(|t| t.name == tname) {
                        t.policies.push(name);
                    }
                }
            } else if low.starts_with("grant") && (low.contains(" anon") || low.contains("authenticated")) {
                if let Some(i) = words.iter().position(|w| *w == "on") {
                    let target = words.get(i + 1).unwrap_or(&"");
                    let tname = table_name(if *target == "table" { words.get(i + 2).unwrap_or(&"") } else { target });
                    if let Some(t) = tables.iter_mut().find(|t| t.name == tname) {
                        t.granted = true;
                    }
                }
            }
        }
    }
    tables
}

/// Juan's rules, as readable warnings: one line per rule with the tables that break it.
pub fn warnings(tables: &[Table]) -> Vec<String> {
    let list = |f: &dyn Fn(&Table) -> bool| tables.iter().filter(|t| f(t)).map(|t| t.name.as_str()).collect::<Vec<_>>();
    let mut out = Vec::new();
    let no_rls = list(&|t| !t.rls);
    if !no_rls.is_empty() {
        out.push(format!("Sin RLS ({}): {} — cualquiera con la anon key las lee y las escribe", no_rls.len(), no_rls.join(", ")));
    }
    let no_grant = list(&|t| !t.granted);
    if !no_grant.is_empty() {
        out.push(format!("Sin GRANT a anon/authenticated ({}): {} — en un proyecto nuevo de Supabase fallan con permission denied (H-02)", no_grant.len(), no_grant.join(", ")));
    }
    out
}

/// `<timestamp>_<words_in_snake_case>.sql`, as `supabase migration new` names them.
pub fn migration_name(stamp: &str, title: &str) -> String {
    let slug: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    format!("{stamp}_{slug}.sql")
}
