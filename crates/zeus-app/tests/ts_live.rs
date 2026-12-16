use zeus_app::ui::lsp_bridge::{ts_live_state, TsLive};

#[test]
fn dev_server_pauses_unless_resumed() {
    assert_eq!(ts_live_state(false, false, false), TsLive::On);
    assert_eq!(ts_live_state(false, true, false), TsLive::PausedForDevServer);
    // Reanudar while Next/Vite runs: live errors come back.
    assert_eq!(ts_live_state(false, true, true), TsLive::On);
}

#[test]
fn off_wins_over_everything() {
    assert_eq!(ts_live_state(true, false, false), TsLive::Off);
    assert_eq!(ts_live_state(true, true, true), TsLive::Off);
}
