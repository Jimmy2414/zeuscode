#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! ZeusCode: `zeuscode [folder]`
extern crate gpui_kit as gpui;


use gpui_kit::*;
use zeus_app::model::components;
use zeus_app::model::settings::{settings_dir, Settings};
use zeus_app::ui::{theme, workspace};
use zeus_app::window_title;
use zeus_core::Lang;

fn main() {
    zeus_core::log::init(env!("CARGO_PKG_VERSION"));
    // Tools ZeusCode downloaded (Node, Git, arduino-cli) go after the user's own PATH: everything
    // ZeusCode launches finds them. Set before any thread starts.
    let tools = components::tools_dir();
    std::env::set_var("PATH", components::with_tools_path(&std::env::var("PATH").unwrap_or_default(), &components::path_dirs(&tools)));
    let args: Vec<String> = std::env::args().collect();
    let wanted = components::parse_components_arg(&args);
    // No folder given: the last project worked on, so ZeusCode opens where it was left.
    let folder = if wanted.is_some() {
        None
    } else {
        zeus_app::model::settings::startup_folder(args.get(1).map(String::as_str), &Settings::load(&settings_dir()).recent_folders)
    };
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        theme::load_bundled(cx);
        theme::apply(&Settings::load(&settings_dir()), None, cx);
        workspace::bind_keys(cx);
        zeus_app::ui::terminal_view::bind_keys(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some(window_title(Lang::Es).into()), ..Default::default() }),
            // Maximized: a fixed size can be taller than small laptop screens and hide the status bar.
            // The size it restores to also fits small screens: the display minus the taskbar.
            window_bounds: Some(WindowBounds::Maximized(Bounds::centered(None, restore_size(cx), cx))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let ws = cx.new(|cx| workspace::Workspace::new(folder.clone(), window, cx));
            // Started by the installer: download what was checked (the ones already there are skipped).
            if let Some(list) = wanted.clone() {
                ws.update(cx, |w, cx| w.open_components(list, window, cx));
            }
            ws
        })
        .detach_and_log_err(cx);
    });
}

/// The un-maximized window: at most 1100 × 680, and never more than 90 % × 85 % of the display, so
/// on a 1280 × 720 laptop its bottom (the status bar) is not under the taskbar.
fn restore_size(cx: &App) -> Size<Pixels> {
    let screen = cx.primary_display().map(|d| d.bounds().size);
    let (w, h) = screen.map_or((1100., 680.), |s| (f32::from(s.width), f32::from(s.height)));
    size(px(1100f32.min(w * 0.9)), px(680f32.min(h * 0.85)))
}
