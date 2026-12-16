//! 🗄️ Supabase: the schema as the project's migrations build it (no database connection), the
//! warnings of Juan's rules, and the migrations with "new", "apply locally" and "copy for prod".

use super::*;
use crate::model::supa_schema::{migration_name, parse_schema, warnings, Table};

#[derive(Clone, Debug, Default)]
pub(crate) struct SupaView {
    pub migrations: Vec<PathBuf>,
    pub tables: Vec<Table>,
    pub warnings: Vec<String>,
    pub open: HashSet<String>,
}

impl Workspace {
    pub(super) fn has_supabase(&self) -> bool {
        self.root.as_ref().is_some_and(|r| r.join("supabase").is_dir())
    }

    pub(super) fn refresh_supabase(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        cx.spawn(async move |this, cx| {
            let (migrations, tables) = cx
                .background_executor()
                .spawn(async move {
                    let dir = root.join("supabase").join("migrations");
                    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
                        .map(|r| r.flatten().map(|e| e.path()).filter(|p| crate::model::sql_safe::is_sql(p)).collect())
                        .unwrap_or_default();
                    files.sort();
                    let texts: Vec<String> = files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).collect();
                    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
                    (files, parse_schema(&refs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.supa.warnings = warnings(&tables);
                this.supa.migrations = migrations;
                this.supa.tables = tables;
                cx.notify();
            });
        })
        .detach();
    }

    /// ＋ Nueva migración: an empty `<fecha>_<nombre>.sql`, opened in the editor.
    fn new_migration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let title = self.supa_name.read(cx).value().trim().to_string();
        if title.is_empty() {
            return;
        }
        let stamp = chrono_stamp();
        let dir = root.join("supabase").join("migrations");
        let path = dir.join(migration_name(&stamp, &title));
        let body = format!("-- {title}\n\n");
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, body)).is_ok() {
            self.supa_name.update(cx, |i, cx| i.set_value("", window, cx));
            self.open_file(path, window, cx);
            self.refresh_supabase(cx);
        }
    }

    pub(super) fn render_supabase(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let section = |title: String| div().px_3().pt_2().text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(theme.muted_foreground).child(title.to_uppercase());
        let tables = self.supa.tables.iter().enumerate().map(|(i, t)| {
            let open = self.supa.open.contains(&t.name);
            let name = t.name.clone();
            v_flex()
                .px_2()
                .child(
                    h_flex()
                        .id(("supa-t", i))
                        .gap_2()
                        .py(px(3.))
                        .cursor_pointer()
                        .child(div().text_xs().text_color(theme.muted_foreground).child(if open { "▾" } else { "▸" }))
                        .child(div().flex_1().text_size(px(12.5)).text_color(theme.foreground).child(t.name.clone()))
                        .child(div().text_size(px(10.5)).text_color(if t.rls { theme.green } else { theme.warning }).child(if t.rls { format!("RLS · {}", t.policies.len()) } else { "sin RLS".into() }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.supa.open.remove(&name) {
                                this.supa.open.insert(name.clone());
                            }
                            cx.notify();
                        })),
                )
                .when(open, |d| {
                    d.children(t.columns.iter().map(|(c, ty)| {
                        h_flex().pl_4().gap_2().text_size(px(11.5)).font_family(theme.mono_font_family.clone()).child(div().text_color(theme.cyan).child(c.clone())).child(div().text_color(theme.muted_foreground).child(ty.clone()))
                    }))
                })
        });
        let migrations = self.supa.migrations.iter().rev().enumerate().map(|(i, m)| {
            let path = m.clone();
            div()
                .id(("supa-m", i))
                .px_3()
                .py(px(2.))
                .text_size(px(11.5))
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.secondary_foreground)
                .cursor_pointer()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .hover(|s| s.text_color(theme.foreground))
                .child(m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                .on_click(cx.listener(move |this, _, window, cx| this.open_file(path.clone(), window, cx)))
        });
        v_flex()
            .id("supabase")
            .size_full()
            .overflow_y_scroll()
            .pb_2()
            .child(section(t(LANG, "supa.tables")))
            .when(self.supa.tables.is_empty(), |d| d.child(div().px_3().text_xs().text_color(theme.muted_foreground).child(t(LANG, "supa.no_tables"))))
            .children(tables)
            .when(!self.supa.warnings.is_empty(), |d| {
                d.child(section(t(LANG, "supa.warnings"))).children(self.supa.warnings.iter().map(|w| div().px_3().text_size(px(11.5)).text_color(theme.warning).child(format!("⚠ {w}"))))
            })
            .child(section(t(LANG, "supa.migrations")))
            .child(
                h_flex()
                    .px_3()
                    .pt_1()
                    .gap_1()
                    .child(div().flex_1().child(gpui_kit::component::input::Input::new(&self.supa_name).small()))
                    .child(Button::new("supa-new").small().primary().label(t(LANG, "supa.new")).on_click(cx.listener(|this, _, window, cx| this.new_migration(window, cx)))),
            )
            .children(migrations)
            .child(div().px_3().pt_2().text_size(px(11.)).text_color(theme.muted_foreground).child(t(LANG, "supa.hint")))
            .into_any_element()
    }
}

/// `YYYYMMDDHHMMSS` in UTC, like `supabase migration new`.
fn chrono_stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (h, m, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}{mo:02}{d:02}{h:02}{m:02}{s:02}")
}
