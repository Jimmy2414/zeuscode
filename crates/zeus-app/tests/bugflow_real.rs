//! 2-D against the real Claude Code: the answer has the shape the editor reads.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zeus_agent::setup::{find_claude, find_node, launch_command, tools_dir};
use zeus_agent::types::{AgentEvent, PromptPart, SessionStart};
use zeus_agent::AgentHandle;
use zeus_app::model::bugflow::{bug_prompt, snippet, why_summary};
use zeus_app::model::modes::options_in;

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_bug_answer_has_why_and_options() {
    let node = find_node().expect("node");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join("zeus-bug-real");
    std::fs::create_dir_all(&cwd).unwrap();
    let (h, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    let end = Instant::now() + Duration::from_secs(150);
    let mut text = String::new();
    let mut sent = false;
    loop {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("event") {
            AgentEvent::Ready if !sent => {
                sent = true;
                let code = "const precio = document.querySelector('input').value;\nconst total = precio + 100;\nconsole.log(total);\n";
                h.prompt(vec![PromptPart::Text(bug_prompt("app.js", 2, None, &snippet(code, 2, 2)))]);
            }
            AgentEvent::Text(t) => text.push_str(&t),
            AgentEvent::TurnEnded(_) => break,
            AgentEvent::Died(d) => panic!("{d}"),
            _ => {}
        }
    }
    h.shutdown();
    println!("{text}");
    println!("why: {:?}  options: {:?}", why_summary(&text), options_in(&text));
    assert!(why_summary(&text).is_some(), "no 'Por qué falla' section");
    assert!(options_in(&text).len() >= 2, "fewer than 2 options");
}
