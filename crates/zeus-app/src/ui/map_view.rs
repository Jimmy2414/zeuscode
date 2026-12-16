//! The Map (Ver → Mapa), full screen: every folder is a card with its files as chips. Drag a file or a
//! folder onto another card to move it; the right panel shows each import line before and after
//! (TypeScript's own rename, and `#include "…"` paths). Cancel is the default, and Ctrl+Z undoes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeus_core::{t, tf, Lang};

use crate::model::map::{
    apply, can_move, changed_lines, folder_tree, include_edits, moved_path, undo, workspace_edit_to_files, FileEdit, FolderNode, LineChange,
    MovePlan, UndoRecord,
};
use crate::model::ts_rename::ts_will_rename;

const LANG: Lang = Lang::Es;
const UNDO_BUTTON: Duration = Duration::from_secs(30);
const TS_TIMEOUT: Duration = Duration::from_secs(10);
/// Chips shown per card; the rest is "+N".
const MAX_CHIPS: usize = 24;
/// Files and lines shown in the imports panel.
const MAX_PREVIEW_FILES: usize = 20;
const MAX_PREVIEW_LINES: usize = 8;
/// Lines of the file preview.
const PREVIEW_LINES: usize = 60;

pub enum MapEvent {
    /// Something was dropped on a folder: the workspace checks open files, then calls `plan`.
    Drop { src: PathBuf, dest_parent: PathBuf },
    /// Files moved (or moved back): the workspace refreshes the tree, Git and open tabs.
    Moved { from: PathBuf, to: PathBuf },
    /// "Ver archivos": back to the editor.
    Close,
    Notify(String),
}

impl EventEmitter<MapEvent> for MapView {}

#[derive(Clone)]
struct Dragged {
    path: PathBuf,
    label: String,
}

struct DragGhost(String);

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().yellow)
            .shadow_md()
            .text_sm()
            .font_family(cx.theme().mono_font_family.clone())
            .child(self.0.clone())
    }
}

/// A plan with the lines it changes, worked out off the UI thread.
#[derive(Clone)]
struct Planned {
    plan: MovePlan,
    preview: Vec<(PathBuf, Vec<LineChange>)>,
}

pub struct MapView {
    root: Option<PathBuf>,
    ts_server: Option<PathBuf>,
    tree: Option<FolderNode>,
    focus: FocusHandle,
    /// The move waiting for Mover/Cancelar; `planning` while it is being worked out.
    pending: Option<Planned>,
    planning: bool,
    busy: bool,
    last_undo: Option<UndoRecord>,
    /// The last move, shown in green with the Deshacer button while it lasts.
    done: Option<(Planned, Instant)>,
    /// Folders whose branch is open in the tree, and folders showing their files as chips.
    expanded: HashSet<PathBuf>,
    /// Ctrl + / Ctrl − / Ctrl + wheel: scale of the concept map (1.0 = normal).
    zoom: f32,
    show_files: HashSet<PathBuf>,
    /// The file clicked (or being moved) and its first lines, read off the UI thread.
    preview: Option<(PathBuf, Vec<String>)>,
    /// The concept map scrolls both ways; dragging the empty background pans it.
    scroll: ScrollHandle,
    /// Where a pan started: the mouse position and the scroll offset then.
    pan: Option<(Point<Pixels>, Point<Pixels>)>,
    /// The right panel can be hidden to give the whole width to the map.
    imports_open: bool,
}

/// The first lines of a file for the preview; binary or unreadable files give a note instead.
fn read_preview(path: &Path) -> Vec<String> {
    use std::io::Read as _;
    let mut buf = Vec::new();
    let ok = std::fs::File::open(path).and_then(|f| f.take(64 * 1024).read_to_end(&mut buf)).is_ok();
    if !ok {
        return vec![t(LANG, "map.preview_unreadable")];
    }
    if buf.contains(&0) {
        return vec![t(LANG, "map.preview_binary")];
    }
    String::from_utf8_lossy(&buf).lines().take(PREVIEW_LINES).map(|l| l.chars().take(160).collect()).collect()
}

/// The node's color, like the architecture tree: root yellow, UI cyan, server purple, data green.
fn kind_color(name: &str, is_root: bool, theme: &gpui_kit::component::Theme) -> Hsla {
    let n = name.to_lowercase();
    if is_root {
        theme.yellow
    } else if ["app", "pages", "components", "ui", "views", "styles", "public", "src"].contains(&n.as_str()) {
        theme.cyan
    } else if ["api", "server", "lib", "services", "actions", "routes", "core", "utils", "hooks"].contains(&n.as_str()) {
        theme.magenta
    } else if ["db", "database", "supabase", "prisma", "migrations", "data", "models", "schema"].contains(&n.as_str()) {
        theme.green
    } else {
        theme.muted_foreground
    }
}

/// Works out a move off the UI thread: `#include` paths, and TypeScript's own rename for JS/TS.
fn compute_plan(root: PathBuf, src: PathBuf, dest: PathBuf, ts_server: Option<PathBuf>) -> Planned {
    let mut edits: Vec<FileEdit> = include_edits(&root, &src, &dest);
    let mut unchecked = Vec::new();
    match ts_server {
        Some(server) => match ts_will_rename(&server, &root, &src, &dest, TS_TIMEOUT) {
            Ok(edit) => {
                for e in workspace_edit_to_files(&edit, |p| std::fs::read_to_string(p).ok()) {
                    if !edits.iter().any(|x| x.path == e.path) {
                        edits.push(e);
                    }
                }
            }
            Err(e) if e == "no-scripts" => {}
            Err(_) => unchecked.push(t(LANG, "map.ts_failed")),
        },
        None => {
            let has_scripts = ignore::WalkBuilder::new(&root).build().flatten().any(|e| {
                matches!(e.path().extension().and_then(|x| x.to_str()), Some("ts" | "tsx" | "js" | "jsx" | "mjs"))
                    && !e.path().components().any(|c| c.as_os_str() == "node_modules")
            });
            if has_scripts {
                unchecked.push(t(LANG, "map.no_ts"));
            }
        }
    }
    edits.sort_by(|a, b| a.path.cmp(&b.path));
    let preview = edits.iter().map(|e| (e.path.clone(), changed_lines(&e.old_text, &e.new_text))).collect();
    Planned { plan: MovePlan { src, dest, edits, unchecked }, preview }
}

impl MapView {
    pub fn new(ts_server: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        MapView {
            root: None,
            ts_server,
            tree: None,
            focus: cx.focus_handle(),
            pending: None,
            planning: false,
            busy: false,
            last_undo: None,
            done: None,
            expanded: HashSet::new(),
            zoom: 1.0,
            show_files: HashSet::new(),
            preview: None,
            scroll: ScrollHandle::new(),
            pan: None,
            imports_open: true,
        }
    }

    pub fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.root = root;
        self.pending = None;
        self.last_undo = None;
        self.done = None;
        self.expanded.clear();
        self.show_files.clear();
        self.preview = None;
        self.reload(cx);
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    /// The file shown in the preview, so leaving the Map can open it in the editor.
    pub fn previewed(&self) -> Option<PathBuf> {
        self.preview.as_ref().map(|(p, _)| p.clone())
    }

    pub fn zoom(&mut self, z: crate::model::zoom::Zoom, cx: &mut Context<Self>) {
        self.zoom = crate::model::zoom::map_zoom(self.zoom, z);
        cx.notify();
    }

    /// A length in the concept map, scaled by the zoom.
    fn z(&self, v: f32) -> Pixels {
        px(v * self.zoom)
    }

    pub fn can_undo(&self) -> bool {
        self.last_undo.is_some()
    }

    /// Reads the folders again, in the background.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.tree = None;
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let r = root.clone();
            let tree = cx.background_executor().spawn(async move { folder_tree(&r) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.root.as_deref() == Some(root.as_path()) {
                    if this.expanded.is_empty() {
                        // first look: the root and its direct folders open
                        this.expanded.insert(tree.path.clone());
                        this.expanded.extend(tree.children.iter().map(|c| c.path.clone()));
                    }
                    this.tree = Some(tree);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Shows `path`'s first lines in the right panel (only files).
    fn show_preview(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.is_file() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let lines = cx.background_executor().spawn(async move { read_preview(&p) }).await;
            let _ = this.update(cx, |this, cx| {
                this.preview = Some((path, lines));
                cx.notify();
            });
        })
        .detach();
    }

    /// Checks the move and works out which lines change; the result waits for Mover/Cancelar.
    pub fn plan(&mut self, src: PathBuf, dest_parent: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let dest = match can_move(&src, &dest_parent) {
            Ok(d) => d,
            Err(key) => {
                if key != "map.same" {
                    cx.emit(MapEvent::Notify(t(LANG, key)));
                }
                return;
            }
        };
        self.planning = true;
        self.pending = None;
        self.done = None;
        self.preview = None;
        self.imports_open = true;
        self.show_preview(src.clone(), cx);
        cx.notify();
        let ts = self.ts_server.clone();
        cx.spawn_in(window, async move |this, cx| {
            let planned = cx.background_executor().spawn(async move { compute_plan(root, src, dest, ts) }).await;
            let _ = this.update(cx, |this, cx| {
                this.planning = false;
                this.pending = Some(planned);
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(planned) = self.pending.take() else { return };
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let p = planned.plan.clone();
            let result = cx.background_executor().spawn(async move { apply(&p) }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(rec) => {
                        this.last_undo = Some(rec);
                        cx.emit(MapEvent::Moved { from: planned.plan.src.clone(), to: planned.plan.dest.clone() });
                        this.done = Some((planned, Instant::now() + UNDO_BUTTON));
                        // hide the green summary and its Deshacer button when the time is up
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(UNDO_BUTTON).await;
                            let _ = this.update(cx, |_, cx| cx.notify());
                        })
                        .detach();
                    }
                    Err(e) if e.to_string().starts_with("changed") => cx.emit(MapEvent::Notify(t(LANG, "map.stale"))),
                    Err(e) => cx.emit(MapEvent::Notify(tf(LANG, "map.failed", &[("error", &e.to_string())]))),
                }
                this.reload(cx);
            });
        })
        .detach();
    }

    /// Moves the last thing back; files changed since then are left as they are.
    pub fn undo_last(&mut self, cx: &mut Context<Self>) {
        let Some(rec) = self.last_undo.take() else { return };
        self.done = None;
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = rec.clone();
            let result = cx.background_executor().spawn(async move { undo(&r) }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(skipped) => {
                        if !skipped.is_empty() {
                            let list: Vec<String> = skipped.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
                            cx.emit(MapEvent::Notify(tf(LANG, "map.undo_skipped", &[("list", &list.join(", "))])));
                        }
                        cx.emit(MapEvent::Moved { from: rec.dest.clone(), to: rec.src.clone() });
                        cx.emit(MapEvent::Notify(t(LANG, "map.undone")));
                    }
                    // Nothing moved back: the tabs stay where the files are.
                    Err(_) => cx.emit(MapEvent::Notify(t(LANG, "map.undo_failed"))),
                }
                this.reload(cx);
            });
        })
        .detach();
    }

    fn rel(&self, p: &Path) -> String {
        let r = self.root.as_deref().and_then(|r| p.strip_prefix(r).ok()).unwrap_or(p);
        let s = r.to_string_lossy().replace('\\', "/");
        if s.is_empty() {
            self.root.as_deref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| ".".into())
        } else {
            s
        }
    }

    fn done_live(&self) -> Option<&Planned> {
        self.done.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(p, _)| p)
    }

    /// The path that was just moved: its card or chip is outlined in yellow.
    fn just_moved(&self) -> Option<&Path> {
        self.done_live().map(|p| p.plan.dest.as_path())
    }

    /// One folder of the concept map: its node, then a line down to its children, side by side.
    fn render_subtree(&self, node: &FolderNode, chip_ids: &mut usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let line = theme.border;
        let open = self.expanded.contains(&node.path) && !node.children.is_empty();
        let mut col = v_flex().flex_none().items_center().child(self.render_node(node, chip_ids, cx));
        if !node.children.is_empty() {
            let toggle_path = node.path.clone();
            col = col.child(div().w(self.z(2.)).h(self.z(10.)).bg(line)).child(
                div()
                    .id(SharedString::from(format!("map-tg-{}", node.path.display())))
                    .size(self.z(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(line)
                    .bg(theme.background)
                    .text_size(self.z(12.))
                    .text_color(theme.muted_foreground)
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.muted_foreground))
                    .child(if open { "−".to_string() } else { format!("+{}", node.children.len()) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&toggle_path) {
                            this.expanded.insert(toggle_path.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        if open {
            let last = node.children.len() - 1;
            let kids: Vec<AnyElement> = node
                .children
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    // the connector on top of each child: half bars meet at a vertical stub, like the page's tree
                    let only = last == 0;
                    let bar = h_flex()
                        .w_full()
                        .h(self.z(22.))
                        .child(div().flex_1().h_full().border_r(self.z(2.)).border_color(line).when(!only && i > 0, |d| d.border_t(self.z(2.))))
                        .child(div().flex_1().h_full().border_color(line).when(!only && i < last, |d| d.border_t(self.z(2.))));
                    v_flex().flex_none().items_center().px(self.z(8.)).child(bar).child(self.render_subtree(c, chip_ids, cx)).into_any_element()
                })
                .collect();
            col = col.child(div().w(self.z(2.)).h(self.z(10.)).bg(line)).child(h_flex().flex_none().items_start().children(kids));
        }
        col.into_any_element()
    }

    /// A folder node: name, file count and, when clicked, its files as chips to drag.
    fn render_node(&self, node: &FolderNode, chip_ids: &mut usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let mono = theme.mono_font_family.clone();
        let is_root = self.root.as_deref() == Some(node.path.as_path());
        let color = kind_color(&node.name, is_root, &theme);
        let title = if is_root { self.rel(&node.path) } else { format!("{}/", node.name) };
        let drop_path = node.path.clone();
        let files_path = node.path.clone();
        let hl = self.just_moved();
        let lit_node = hl == Some(node.path.as_path());
        let showing = self.show_files.contains(&node.path);
        let mut chips: Vec<AnyElement> = Vec::new();
        if showing {
            for name in node.file_names.iter().take(MAX_CHIPS) {
                let path = node.path.join(name);
                let lit = hl == Some(path.as_path());
                *chip_ids += 1;
                chips.push(
                    div()
                        .id(("map-chip", *chip_ids))
                        .px(self.z(8.))
                        .py(self.z(2.))
                        .rounded(self.z(6.))
                        .text_size(self.z(12.))
                        .font_weight(FontWeight::NORMAL)
                        .font_family(mono.clone())
                        .bg(theme.secondary)
                        .border_1()
                        .border_color(if lit { theme.yellow } else { theme.border })
                        .cursor_grab()
                        .hover(|s| s.border_color(theme.muted_foreground))
                        .on_drag(Dragged { path: path.clone(), label: name.clone() }, |d, _, _, cx| cx.new(|_| DragGhost(d.label.clone())))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.show_preview(path.clone(), cx);
                        }))
                        .child(name.clone())
                        .into_any_element(),
                );
            }
            if node.file_names.len() > MAX_CHIPS {
                chips.push(div().text_size(self.z(12.)).text_color(theme.muted_foreground).child(format!("+{}", node.file_names.len() - MAX_CHIPS)).into_any_element());
            }
        }
        let yellow = theme.yellow;
        let mut el = v_flex()
            .id(SharedString::from(format!("map-node-{}", node.path.display())))
            .items_center()
            .gap(self.z(2.))
            .min_w(self.z(110.))
            .max_w(self.z(260.))
            .px(self.z(12.))
            .py(self.z(8.))
            .rounded(self.z(12.))
            .bg(theme.group_box)
            .border_1()
            .border_color(if lit_node { yellow } else { color.opacity(0.55) })
            .when(is_root || lit_node, |d| d.shadow_lg())
            .cursor_pointer()
            // a press on a node is a click or a drag, never a pan of the background
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                this.focus.focus(window, cx);
                cx.stop_propagation();
            }))
            .drag_over::<Dragged>(move |s, _, _, _| s.border_color(yellow).bg(yellow.opacity(0.10)))
            .on_drop(cx.listener(move |_, d: &Dragged, _, cx| {
                cx.emit(MapEvent::Drop { src: d.path.clone(), dest_parent: drop_path.clone() });
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.show_files.remove(&files_path) {
                    this.show_files.insert(files_path.clone());
                }
                cx.notify();
            }))
            .child(div().text_size(self.z(14.)).font_weight(FontWeight::BOLD).text_color(theme.foreground).whitespace_nowrap().child(title))
            .child(div().text_size(self.z(12.)).font_family(mono.clone()).text_color(color).child(tf(LANG, "map.node_files", &[("n", &node.files.to_string())])))
            .when(!chips.is_empty(), |d| d.child(h_flex().pt(self.z(4.)).flex_wrap().justify_center().gap(self.z(4.)).children(chips)));
        if !is_root {
            let label = format!("📂 {}/", node.name);
            el = el.on_drag(Dragged { path: node.path.clone(), label }, |d, _, _, cx| cx.new(|_| DragGhost(d.label.clone())));
        }
        el.into_any_element()
    }

    /// One file's lines in the imports panel: red before and green after, or only green once moved.
    fn render_preview(&self, path: &Path, lines: &[LineChange], moved: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let mono = theme.mono_font_family.clone();
        let row = |sign: &str, n: usize, text: &str, color: Hsla| {
            h_flex()
                .gap_2()
                .px_2()
                .py(px(2.))
                .rounded_sm()
                .bg(color.opacity(0.12))
                .child(div().w(px(32.)).text_color(theme.muted_foreground).child(format!("{sign}{n}")))
                .child(div().flex_1().text_color(color).overflow_hidden().whitespace_nowrap().child(text.to_string()))
        };
        let mut col = v_flex()
            .gap(px(2.))
            .font_family(mono)
            .text_xs()
            .child(div().pt_2().text_color(theme.muted_foreground).child(format!("// {}", self.rel(path))));
        for c in lines.iter().take(MAX_PREVIEW_LINES) {
            if !moved {
                col = col.child(row("−", c.line, &c.before, theme.red));
            }
            col = col.child(row("+", c.line, &c.after, theme.green));
        }
        if lines.len() > MAX_PREVIEW_LINES {
            col = col.child(div().text_color(theme.muted_foreground).child(format!("… +{}", lines.len() - MAX_PREVIEW_LINES)));
        }
        if lines.is_empty() {
            col = col.child(div().text_color(theme.muted_foreground).child(t(LANG, "map.changes_inside")));
        }
        col.into_any_element()
    }

    /// The file's first lines, numbered, in a code box.
    fn render_file_preview(&self, max: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, lines) = self.preview.as_ref()?;
        let theme = cx.theme().clone();
        let rows: Vec<AnyElement> = lines
            .iter()
            .take(max)
            .enumerate()
            .map(|(i, l)| {
                h_flex()
                    .gap_3()
                    .child(div().w(px(28.)).flex_none().text_color(theme.muted_foreground).child((i + 1).to_string()))
                    .child(div().flex_1().whitespace_nowrap().overflow_hidden().child(if l.is_empty() { " ".to_string() } else { l.clone() }))
                    .into_any_element()
            })
            .collect();
        Some(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .text_xs()
                        .child(div().text_color(theme.muted_foreground).child(t(LANG, "map.preview")))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(self.rel(path))),
                )
                .child(
                    v_flex()
                        .p_2()
                        .rounded_md()
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .children(rows)
                        .when(lines.len() > max, |d| d.child(div().text_color(theme.muted_foreground).child("…"))),
                )
                .into_any_element(),
        )
    }

    fn render_imports(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let mut body = v_flex().gap_2();
        if self.planning {
            body = body.child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "map.planning"))).children(self.render_file_preview(14, cx));
        } else if self.busy {
            body = body.child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "map.moving")));
        } else if let Some(p) = self.pending.clone() {
            let risky = !p.plan.unchecked.is_empty();
            body = body.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tf(
                LANG,
                "map.plan",
                &[("src", &self.rel(&p.plan.src)), ("dest", &self.rel(&p.plan.dest)), ("n", &p.plan.edits.len().to_string())],
            )));
            body = body.children(self.render_file_preview(14, cx));
            if p.preview.is_empty() {
                body = body.child(div().text_xs().text_color(theme.muted_foreground).child(t(LANG, "map.no_imports")));
            }
            for (path, lines) in p.preview.iter().take(MAX_PREVIEW_FILES) {
                body = body.child(self.render_preview(path, lines, false, cx));
            }
            if p.preview.len() > MAX_PREVIEW_FILES {
                body = body.child(div().text_xs().child(format!("… +{}", p.preview.len() - MAX_PREVIEW_FILES)));
            }
            for u in &p.plan.unchecked {
                body = body.child(div().text_xs().text_color(theme.danger).child(format!("⚠ {u}")));
            }
            if risky {
                body = body.child(div().text_xs().text_color(theme.danger).child(t(LANG, "map.unchecked_warn")));
            }
            let mover = if risky {
                Button::new("map-move").small().danger().label(t(LANG, "map.move_unchecked"))
            } else {
                Button::new("map-move").small().outline().label(t(LANG, "map.move"))
            };
            body = body.child(
                h_flex()
                    .gap_2()
                    .pt_2()
                    // Cancelar first and primary: the safe choice is the default.
                    .child(Button::new("map-cancel").small().primary().label(t(LANG, "map.cancel")).on_click(cx.listener(|this, _, _, cx| {
                        this.pending = None;
                        cx.notify();
                    })))
                    .child(mover.on_click(cx.listener(|this, _, _, cx| this.confirm(cx)))),
            );
        } else if let Some(p) = self.done_live().cloned() {
            body = body.child(
                h_flex()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(theme.green.opacity(0.1))
                    .border_1()
                    .border_color(theme.green.opacity(0.35))
                    .child(div().flex_1().text_sm().text_color(theme.green).child(tf(LANG, "map.moved_n", &[("n", &p.plan.edits.len().to_string())])))
                    .child(Button::new("map-undo").xsmall().outline().label(t(LANG, "map.undo")).on_click(cx.listener(|this, _, _, cx| this.undo_last(cx)))),
            );
            for (path, lines) in p.preview.iter().take(MAX_PREVIEW_FILES) {
                let now = moved_path(path, &p.plan.src, &p.plan.dest);
                body = body.child(self.render_preview(&now, lines, true, cx));
            }
        } else if let Some(prev) = self.render_file_preview(PREVIEW_LINES, cx) {
            body = body.child(prev).when(self.last_undo.is_some(), |b| {
                b.child(Button::new("map-undo-late2").xsmall().ghost().label(t(LANG, "map.undo")).on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))))
            });
        } else {
            body = body.child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "map.idle"))).when(self.last_undo.is_some(), |b| {
                b.child(Button::new("map-undo-late").xsmall().ghost().label(t(LANG, "map.undo")).on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))))
            });
        }
        v_flex()
            .size_full()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                h_flex()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .child("✍️")
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t(LANG, "map.imports_title"))),
            )
            .child(div().id("map-imports").flex_1().min_h_0().overflow_y_scroll().p_4().child(body))
            .into_any_element()
    }
}

impl Render for MapView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tree = self.tree.clone();
        let mut chip_ids = 0;
        let diagram = tree.as_ref().map(|t| self.render_subtree(t, &mut chip_ids, cx));
        let loading = tree.is_none();
        v_flex()
            .id("map")
            .track_focus(&self.focus)
            .size_full()
            .p_3()
            .gap_3()
            .bg(theme.background)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.focus.focus(window, cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                if k.modifiers.control && !k.modifiers.shift && k.key == "z" {
                    this.undo_last(cx);
                    cx.stop_propagation();
                } else if k.key == "escape" && this.pending.is_some() {
                    this.pending = None;
                    cx.notify();
                } else if k.key == "escape" {
                    // Esc with nothing pending: back to the files, like Ver archivos.
                    cx.emit(MapEvent::Close);
                }
            }))
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .child(div().text_lg().child("🗺️"))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child(t(LANG, "map.title")))
                    // The hint gives way (cut with "…", whole in the tooltip) so the buttons always show.
                    .child(
                        div()
                            .id("map-hint")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(t(LANG, "map.hint"))
                            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t(LANG, "map.hint")).build(window, cx)),
                    )
                    .child(Button::new("map-center").xsmall().ghost().label("⌖").tooltip(t(LANG, "map.center")).on_click(cx.listener(|this, _, _, cx| {
                        this.scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    })))
                    .child(
                        Button::new("map-imports-toggle")
                            .xsmall()
                            .ghost()
                            .label(if self.imports_open { t(LANG, "map.hide_imports") } else { t(LANG, "map.show_imports") })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.imports_open = !this.imports_open;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("map-reload").xsmall().ghost().label("↻").tooltip(t(LANG, "map.reload")).on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
                    .child(Button::new("map-close").small().primary().label(format!("📁 {}", t(LANG, "map.files"))).on_click(cx.listener(|_, _, _, cx| cx.emit(MapEvent::Close)))),
            )
            .child({
                let tree_area = div()
                    .id("map-tree")
                    .size_full()
                    .flex()
                    // items_start: the diagram keeps its own height (a stretched child never overflows,
                    // so there was nothing to scroll vertically).
                    .items_start()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .p_6()
                    .when(self.pan.is_some(), |d| d.cursor(CursorStyle::ClosedHand))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        this.focus.focus(window, cx);
                        this.pan = Some((ev.position, this.scroll.offset()));
                        cx.notify();
                    }))
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        let Some((start, from)) = this.pan else { return };
                        if ev.pressed_button != Some(MouseButton::Left) {
                            this.pan = None;
                            cx.notify();
                            return;
                        }
                        let max = this.scroll.max_offset();
                        let x = (from.x + (ev.position.x - start.x)).clamp(-max.x, px(0.));
                        let y = (from.y + (ev.position.y - start.y)).clamp(-max.y, px(0.));
                        this.scroll.set_offset(point(x, y));
                        cx.notify();
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.pan = None;
                        cx.notify();
                    }))
                    .when(loading, |d| d.child(div().text_sm().text_color(theme.muted_foreground).child(t(LANG, "map.loading"))))
                    // flex_none keeps the diagram at its own width, so it scrolls instead of being cut
                    .child(div().flex_none().mx_auto().children(diagram));
                div().flex_1().min_h_0().w_full().child(h_resizable("map-split")
                    .child(resizable_panel().size_range(px(240.)..Pixels::MAX).child(tree_area))
                    .child(
                        resizable_panel()
                            .size(px(420.))
                            .size_range(px(260.)..Pixels::MAX)
                            .visible(self.imports_open)
                            .child(div().size_full().pl_2().child(self.render_imports(cx))),
                    ))
            })
    }
}
