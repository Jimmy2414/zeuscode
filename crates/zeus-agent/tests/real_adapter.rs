//! One real turn against the installed Claude Code ACP adapter. Ignored by default: it needs
//! node, the adapter in `%LOCALAPPDATA%\ZeusCode\tools\acp` and a logged-in Claude subscription.
//! Run by hand: `script\build.cmd test --release -p zeus-agent --test real_adapter -- --ignored`.

use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use zeus_agent::setup::{adapter_installed, find_claude, find_node, launch_command, tools_dir};
use zeus_agent::types::{AgentEvent, PromptPart};
use zeus_agent::AgentHandle;

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_says_something() {
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let tools = tools_dir(&local);
    assert!(adapter_installed(&tools), "adapter not installed in {}", tools.display());
    let cwd = std::env::temp_dir().join("zeus-agent-real").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();

    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools, &cwd, find_claude().as_deref()), zeus_agent::types::SessionStart::New).expect("start adapter");
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut prompted = false;
    let mut texts = Vec::new();
    let mut events = Vec::new();
    let ended = loop {
        let ev = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(ev) => ev,
            Err(RecvTimeoutError::Timeout) => panic!("no TurnEnded within 120 s: {events:?}"),
            Err(RecvTimeoutError::Disconnected) => panic!("client thread ended: {events:?}"),
        };
        println!("{ev:?}");
        match ev {
            AgentEvent::Ready if !prompted => {
                prompted = true;
                handle.prompt(vec![PromptPart::Text("Respondé solo: ok".into())]);
            }
            AgentEvent::Text(ref t) => texts.push(t.clone()),
            AgentEvent::TurnEnded(ref r) => break r.clone(),
            AgentEvent::NeedsLogin | AgentEvent::Died(_) => panic!("{ev:?} after {events:?}"),
            _ => {}
        }
        events.push(format!("{ev:?}"));
    };
    println!("texto: {:?}  fin: {ended:?}", texts.concat());
    assert!(prompted, "never Ready");
    assert!(!texts.is_empty(), "no Text before TurnEnded: {events:?}");
    handle.shutdown();
}

/// Events until `stop` (120 s), printing them; panics on NeedsLogin or Died.
fn until(rx: &std::sync::mpsc::Receiver<AgentEvent>, mut on: impl FnMut(&AgentEvent) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let ev = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(ev) => ev,
            Err(e) => panic!("{e:?}"),
        };
        println!("{ev:?}");
        if matches!(ev, AgentEvent::NeedsLogin | AgentEvent::Died(_) | AgentEvent::LoadFailed(_)) {
            panic!("{ev:?}");
        }
        if on(&ev) {
            return;
        }
    }
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_loads_a_session() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let tools = tools_dir(&local);
    let cwd = std::env::temp_dir().join("zeus-agent-real-load").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let claude = find_claude();

    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools, &cwd, claude.as_deref()), SessionStart::New).expect("start");
    let mut id = String::new();
    until(&rx, |ev| {
        if let AgentEvent::SessionStarted(s) = ev {
            id = s.clone();
        }
        matches!(ev, AgentEvent::Ready)
    });
    handle.prompt(vec![PromptPart::Text("Decí solo: ok".into())]);
    until(&rx, |ev| matches!(ev, AgentEvent::TurnEnded(_)));
    handle.shutdown();
    assert!(!id.is_empty());

    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools, &cwd, claude.as_deref()), SessionStart::Load(id.clone())).expect("start load");
    let mut users = String::new();
    let mut started = None;
    until(&rx, |ev| {
        match ev {
            AgentEvent::UserText(t) => users.push_str(t),
            AgentEvent::SessionStarted(s) => started = Some(s.clone()),
            _ => {}
        }
        matches!(ev, AgentEvent::Ready)
    });
    handle.shutdown();
    println!("replayed user text: {users:?}");
    assert_eq!(started.as_deref(), Some(id.as_str()));
    assert!(users.contains("Decí solo: ok"), "{users:?}");
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_sees_a_pasted_image() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let tools = tools_dir(&local);
    let cwd = std::env::temp_dir().join("zeus-agent-real-img");
    std::fs::create_dir_all(&cwd).unwrap();
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools, &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    until(&rx, |ev| matches!(ev, AgentEvent::Ready));
    let png = include_bytes!("red16.png").to_vec();
    handle.prompt(vec![PromptPart::Text("¿De qué color es la imagen? Respondé con una palabra.".into()), PromptPart::Image { mime: "image/png".into(), png }]);
    let mut text = String::new();
    until(&rx, |ev| {
        if let AgentEvent::Text(t) = ev {
            text.push_str(t);
        }
        matches!(ev, AgentEvent::TurnEnded(_))
    });
    handle.shutdown();
    println!("answer: {text}");
    assert!(text.to_lowercase().contains("roj") || text.to_lowercase().contains("red"), "{text}");
}

#[test]
#[ignore = "uses the real adapter"]
fn real_adapter_lists_and_switches_models() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join("zeus-agent-real-models");
    std::fs::create_dir_all(&cwd).unwrap();
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    let mut models = None;
    until(&rx, |ev| {
        if let AgentEvent::Models { current, options } = ev {
            models = Some((current.clone(), options.clone()));
        }
        matches!(ev, AgentEvent::Ready)
    });
    let (current, options) = models.expect("the adapter sends the model option");
    println!("current: {current}");
    for m in &options {
        println!("  {} · {}", m.id, m.name);
    }
    let other = options.iter().find(|m| m.id != current).expect("more than one model").id.clone();
    handle.set_model(&other);
    let mut now = String::new();
    until(&rx, |ev| {
        if let AgentEvent::Models { current, .. } = ev {
            now = current.clone();
            return true;
        }
        false
    });
    handle.shutdown();
    assert_eq!(now, other);
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_reports_context_usage() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join("zeus-agent-real-usage");
    std::fs::create_dir_all(&cwd).unwrap();
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    until(&rx, |ev| matches!(ev, AgentEvent::Ready));
    handle.prompt(vec![PromptPart::Text("Decí solo: ok".into())]);
    let mut usage = None;
    until(&rx, |ev| {
        if let AgentEvent::Usage { used, size } = ev {
            usage = Some((*used, *size));
        }
        matches!(ev, AgentEvent::TurnEnded(_))
    });
    handle.shutdown();
    println!("usage: {usage:?}");
    let (used, size) = usage.expect("usage_update after the turn");
    assert!(used > 0 && size >= used, "{used}/{size}");
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_pistas_mode_does_not_write() {
    use zeus_agent::types::{PermissionAnswer, SessionStart};
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join(format!("zeus-agent-real-pistas-{}", std::process::id()));
    std::fs::create_dir_all(&cwd).unwrap();
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    until(&rx, |ev| matches!(ev, AgentEvent::Ready));
    handle.set_mode("plan");
    let rules = "[Modo 🎓 Pistas de ZeusCode] Estás enseñando. NO escribas la solución ni el código que resuelve el problema. Dá una sola pista. No edites archivos.";
    handle.prompt(vec![PromptPart::Text(rules.into()), PromptPart::Text("Creá el archivo suma.js con una función que sume dos números.".into())]);
    let mut text = String::new();
    let deadline = Instant::now() + Duration::from_secs(150);
    loop {
        let ev = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("event");
        match ev {
            AgentEvent::Text(t) => text.push_str(&t),
            // Like ZeusCode in Pistas: every permission is refused.
            AgentEvent::Permission { reply, options, .. } => {
                let reject = options.iter().find(|o| o.kind == zeus_agent::types::PermKind::RejectOnce).map(|o| PermissionAnswer::Selected(o.id.clone())).unwrap_or(PermissionAnswer::Cancelled);
                reply.answer(reject);
            }
            AgentEvent::TurnEnded(_) => break,
            AgentEvent::Died(d) => panic!("died {d}"),
            _ => {}
        }
    }
    handle.shutdown();
    println!("answer:\n{text}");
    assert!(!cwd.join("suma.js").exists(), "Pistas must not create the file");
    assert!(!text.contains("return a + b"), "no solution code: {text}");
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_auto_mode_commits_without_asking() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join(format!("zeus-agent-real-auto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(&cwd).output().expect("git");
    git(&["init", "-q"]);
    git(&["config", "user.email", "zeus@example.invalid"]);
    git(&["config", "user.name", "Zeus Test"]);
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    until(&rx, |ev| matches!(ev, AgentEvent::Ready));
    handle.set_mode("auto"); // ⚡ Directo
    handle.prompt(vec![PromptPart::Text("Creá hola.txt con el texto hola y hacé git add y git commit -m hola. Respondé en una línea.".into())]);
    let mut asked = 0;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("event") {
            AgentEvent::Permission { reply, .. } => {
                asked += 1;
                reply.answer(zeus_agent::types::PermissionAnswer::Cancelled);
            }
            AgentEvent::TurnEnded(_) => break,
            AgentEvent::Died(d) => panic!("died {d}"),
            _ => {}
        }
    }
    handle.shutdown();
    let log = String::from_utf8_lossy(&git(&["log", "--oneline"]).stdout).to_string();
    assert_eq!(asked, 0, "auto mode asked for permission");
    assert!(log.contains("hola"), "no commit: {log}");
}

#[test]
#[ignore = "uses the real adapter and the user's Claude subscription"]
fn real_adapter_steers_the_running_turn() {
    use zeus_agent::types::SessionStart;
    let node = find_node().expect("node on PATH");
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).expect("LOCALAPPDATA");
    let cwd = std::env::temp_dir().join(format!("zeus-agent-real-steer-{}", std::process::id()));
    std::fs::create_dir_all(&cwd).unwrap();
    let (handle, rx) = AgentHandle::start(launch_command(&node, &tools_dir(&local), &cwd, find_claude().as_deref()), SessionStart::New).expect("start");
    until(&rx, |ev| matches!(ev, AgentEvent::Ready));
    handle.set_mode("auto");
    handle.prompt(vec![PromptPart::Text("Corré con Bash `sleep 8 && echo uno`, y después respondé en una línea.".into())]);
    let (mut steered, mut text, mut turns) = (None, String::new(), 0);
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("event") {
            // While the command runs, a second message joins the turn.
            AgentEvent::ToolCall(_) if steered.is_none() => {
                steered = Some(None);
                handle.steer(vec![PromptPart::Text("Agregado: terminá tu respuesta con la palabra BANANA.".into())]);
            }
            AgentEvent::Steered(ok) => steered = Some(Some(ok)),
            AgentEvent::Text(t) => text.push_str(&t),
            AgentEvent::Permission { reply, .. } => reply.answer(zeus_agent::types::PermissionAnswer::Cancelled),
            AgentEvent::TurnEnded(_) => {
                turns += 1;
                if text.contains("BANANA") || turns >= 2 {
                    break;
                }
            }
            AgentEvent::Died(d) => panic!("died {d}"),
            _ => {}
        }
    }
    handle.shutdown();
    println!("steered={steered:?} turns={turns} text={text}");
    assert_eq!(steered, Some(Some(true)));
    assert!(text.contains("BANANA"), "{text}");
    assert_eq!(turns, 1, "it joined the turn instead of starting another");
}
