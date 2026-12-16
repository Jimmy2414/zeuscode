use zeus_app::{bottom_bar_text, window_title};
use zeus_board::{DetectedPort, PortChoice};
use zeus_core::Lang;

fn nano() -> DetectedPort {
    DetectedPort { address: "COM6".into(), vid: Some(0x1A86), pid: Some(0x7523), fqbn: None, board_name: None }
}

#[test]
fn title_starts_with_name() {
    assert!(window_title(Lang::Es).starts_with("ZeusCode"));
    assert!(window_title(Lang::Es).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn bottom_bar_no_board() {
    assert_eq!(bottom_bar_text(&PortChoice::None, Lang::Es), "Conectá la placa por USB");
    assert_eq!(bottom_bar_text(&PortChoice::None, Lang::En), "Connect the board via USB");
}

#[test]
fn bottom_bar_one_board_shows_name_and_port() {
    let uno = DetectedPort { address: "COM3".into(), vid: Some(0x2341), pid: Some(0x43), fqbn: Some("arduino:avr:uno".into()), board_name: Some("Arduino Uno".into()) };
    assert_eq!(bottom_bar_text(&PortChoice::One(uno), Lang::Es), "Arduino Uno · COM3");
}

#[test]
fn bottom_bar_clone_is_named_nano() {
    assert_eq!(bottom_bar_text(&PortChoice::One(nano()), Lang::Es), "Arduino Nano (clon CH340) · COM6");
}

#[test]
fn bottom_bar_many() {
    assert_eq!(bottom_bar_text(&PortChoice::Many(vec![nano(), nano()]), Lang::Es), "Hay varias placas conectadas: elegí una");
}

#[test]
fn missing_cli_is_not_reported_as_no_board() {
    use zeus_app::board_status_text;
    use zeus_board::BoardError;
    use zeus_core::ToolError;
    let r: Result<PortChoice, BoardError> = Err(BoardError::Tool(ToolError::ToolMissing("arduino-cli".into())));
    assert_eq!(board_status_text(&r, Lang::Es), "Falta una herramienta de ZeusCode (arduino-cli). Reinstalá ZeusCode para recuperarla.");
    assert_eq!(board_status_text(&Ok(PortChoice::None), Lang::Es), "Conectá la placa por USB");
}

#[test]
fn ai_keys_exist_in_both_languages() {
    use zeus_core::t;
    let keys = [
        "ai.title", "ai.placeholder", "ai.status_button", "cmd.toggle_assistant",
        "ai.thinking", "ai.ready", "ai.connecting", "ai.stop", "ai.close", "ai.send", "ai.copy",
        "ai.thought", "ai.auto_allowed",
        "ai.perm.edit", "ai.perm.run", "ai.accept", "ai.save_accept", "ai.reject", "ai.allow_always",
        "ai.accepted", "ai.rejected", "ai.cancelled",
        "ai.unsaved", "ai.lines",
        "ai.no_folder", "ai.need_node", "ai.install_title", "ai.install", "ai.installing",
        "ai.login_title", "ai.login_hint", "ai.open_terminal", "ai.retry",
        "ai.died", "ai.restart", "ai.usage_label", "ai.save_failed", "ai.busy",
        "ai.turn_failed", "ai.turn_max_tokens", "ai.turn_refused", "ai.not_connected", "ai.agent_ended",
        "ai.err_auth", "ai.err_model", "ai.err_limit", "ai.err_network", "ai.err_adapter",
        "ai.fix_update_claude", "ai.fix_login", "ai.fix_retry", "ai.fix_update_adapter", "ai.fix_install_claude",
        "ai.need_claude_title", "ai.install_in_terminal", "ai.need_claude_hint", "ai.check_again",
        "ai.claude_outdated", "ai.update", "ai.adapter_outdated", "ai.update_adapter", "ai.update_hint",
        "chats.title", "chats.new", "chats.untitled", "chats.rename", "chats.delete", "chats.delete_confirm",
        "chats.needs_you", "chats.done", "chats.cut", "chats.loading", "chats.no_room", "ai.chat_load_failed",
        "chats.start_again", "chats.empty", "chats.needs_you_notice", "chats.delete_title",
        "chats.quit_title", "chats.quit_working", "chats.quit_anyway",
        "wt.working", "wt.files", "wt.view", "wt.merge", "wt.discard", "wt.discard_title", "wt.discard_confirm",
        "comp.title", "comp.hint", "comp.node", "comp.git", "comp.arduino", "comp.claude", "comp.checking", "comp.missing",
        "comp.download", "comp.cancel", "comp.downloading", "comp.cores", "comp.failed", "comp.hash", "comp.claude_install",
        "cmd.components", "ai.download_node",
        "ai.screenshot", "ai.screenshots_sent", "project.none", "project.switch", "project.gone",
        "ai.model", "ai.model_hint", "plans.title", "plans.none", "plans.chat", "plans.ask",
        "board.title", "board.working", "board.need", "board.done", "board.files", "board.quiet", "usage.limit", "usage.context",
        "git.create_pr", "git.pr_created", "git.pr_failed",
        "mode.pistas", "mode.guiado", "mode.directo", "mode.pistas_desc", "mode.guiado_desc", "mode.directo_desc", "mode.tip",
        "mode.next_hint", "mode.next_hint_ask", "mode.pick", "mode.pick_ask", "mode.pistas_blocked",
        "bug.explain", "cmd.explain_error",
        "supa.tables", "supa.no_tables", "supa.warnings", "supa.migrations", "supa.new", "supa.name_placeholder", "supa.hint", "api.title", "api.new", "api.none", "api.run",
        "cmd.arch_new", "cmd.arch_review", "cmd.create_test", "menu.help", "help.report", "help.idea", "help.docs", "help.about", "help.about_text", "plans.choose_dir", "linear.filters_btn", "linear.team", "linear.project", "linear.all_teams", "linear.all_projects", "linear.show_review", "linear.checking", "linear.go_branch", "linear.no_branch", "linear.create_branch", "linear.open", "linear.branch_name", "linear.from", "linear.pick_base", "linear.move_state", "linear.confirm", "linear.switched", "linear.everyone", "linear.unassigned", "prside.none", "prside.loading", "prside.checks", "prside.reviews", "prside.files", "prside.description", "prside.comments", "git.comments", "git.ask_review", "git.ask_review_copied", "git.resolve_ai", "git.e2e", "git.e2e_pr", "git.branch_search", "git.fetch", "git.remote_tag", "git.branch_count", "git.open_in", "git.in_worktree", "git.open_folder",
        "practices.title", "practices.no_env_leak", "practices.linter", "practices.formatter", "practices.tests", "practices.readme", "practices.env_example", "practices.ci", "practices.fix", "practices.ask",
        "pr.title", "pr.no_base", "pr.commits", "pr.files", "pr.message", "pr.draft", "pr.create", "pr.creating", "pr.cmd_hint",
        "linear.need_token", "linear.save", "linear.loading", "linear.none", "linear.start", "linear.started", "linear.failed", "linear.forget",
        "ai.secret_warning", "cmd.changed_tests", "tests.none", "sql.local", "sql.copy_prod", "sql.copied",
        "debug.title", "debug.continue_tip", "debug.over_tip", "debug.into_tip", "debug.out_tip", "debug.stop_tip",
        "debug.paused", "debug.running", "debug.hint", "debug.stack", "debug.only_js", "debug.started", "debug.ended", "debug.failed",
        "brain.title", "brain.state", "brain.to_chat", "brain.log", "brain.open", "brain.no_vault", "brain.no_note", "brain.ask_read", "brain.ask_log",
        "rewind.link", "rewind.title", "rewind.confirm", "rewind.do", "rewind.done",
        "update.available", "update.downloading", "update.failed",
        "servers.title", "servers.none", "servers.open", "servers.count", "servers.stop_title", "servers.stop_confirm",
        "wt.merged", "wt.delete_copy", "wt.conflicts", "wt.ask_chat", "wt.dirty_tabs", "wt.merge_failed", "wt.changes_title",
    ];
    for lang in [Lang::Es, Lang::En] {
        for k in keys {
            let v = t(lang, k);
            assert_ne!(v, k, "missing {k} in {lang:?}");
            assert!(!v.is_empty(), "empty {k} in {lang:?}");
        }
    }
    // English must have its own text, not the Spanish fallback.
    for k in keys {
        if k == "ai.status_button" || k == "ai.usage_label" || k == "chats.title" || k == "plans.chat" {
            continue;
        }
        assert_ne!(t(Lang::En, k), t(Lang::Es, k), "{k} is not translated to English");
    }
    assert_eq!(t(Lang::Es, "ai.auto_allowed"), "permitido por tu configuración de Claude");
    assert_eq!(t(Lang::Es, "ai.perm.edit"), "Quiere editar {file}");
}
