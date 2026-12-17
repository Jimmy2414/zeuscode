use zeus_agent::types::SlashCommand;
use zeus_app::ui::assistant::{slash_filter, split_namespace};

fn cmds() -> Vec<SlashCommand> {
    let c = |n: &str| SlashCommand { name: n.into(), description: String::new(), hint: None };
    vec![c("compact"), c("review"), c("skill:backend-development:api-design")]
}

#[test]
fn slash_alone_lists_all() {
    assert_eq!(slash_filter(&cmds(), "/"), vec![0, 1, 2]);
}

#[test]
fn prefix_filters_case_insensitive() {
    assert_eq!(slash_filter(&cmds(), "/re"), vec![1]);
    assert_eq!(slash_filter(&cmds(), "/RE"), vec![1]);
    assert_eq!(slash_filter(&cmds(), "/skill:"), vec![2]);
}

#[test]
fn no_match_or_no_slash_is_empty() {
    assert!(slash_filter(&cmds(), "/x").is_empty());
    assert!(slash_filter(&cmds(), "hola").is_empty());
    assert!(slash_filter(&cmds(), "").is_empty());
}

#[test]
fn a_space_closes_the_list() {
    assert!(slash_filter(&cmds(), "/compact more").is_empty());
    assert!(slash_filter(&cmds(), "/compact ").is_empty());
    assert!(slash_filter(&cmds(), "/re\nx").is_empty());
}

#[test]
fn namespace_is_split_off() {
    assert_eq!(split_namespace("skill:backend-development:api-design"), ("skill:backend-development:", "api-design"));
    assert_eq!(split_namespace("review"), ("", "review"));
}

#[test]
fn unknown_command_is_caught_before_sending() {
    use zeus_app::ui::assistant::unknown_slash;
    // Not offered by Claude Code here (like /mcp, a terminal-only command): caught.
    assert_eq!(unknown_slash(&cmds(), "/mcp"), Some("mcp".to_string()));
    assert_eq!(unknown_slash(&cmds(), "/MCP list"), Some("MCP".to_string()));
    // Known ones, with or without arguments, and ZeusCode's own /model go through.
    assert_eq!(unknown_slash(&cmds(), "/review"), None);
    assert_eq!(unknown_slash(&cmds(), "/compact keep the plan"), None);
    assert_eq!(unknown_slash(&cmds(), "/model sonnet"), None);
    // Plain text, or a path that starts with "/", is a normal message.
    assert_eq!(unknown_slash(&cmds(), "arreglá esto"), None);
    assert_eq!(unknown_slash(&cmds(), "/src/app.ts falla"), None);
    assert_eq!(unknown_slash(&cmds(), "/"), None);
    // Before Claude sent its list nothing is judged.
    assert_eq!(unknown_slash(&[], "/mcp"), None);
}
