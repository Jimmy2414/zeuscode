//! The chat index (2-B Task 2): metadata only, stable path per project, safe with a broken file.
use std::path::{Path, PathBuf};
use zeus_app::model::chats::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join("zeus-chats-tests").join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn index_round_trip_has_only_metadata() {
    let dir = tmp("rt");
    let proj = Path::new(r"C:\proj");
    let mut i = ChatIndex::load(&dir, proj);
    let id = i.create(AgentKind::Claude, 100);
    i.title_if_new(&id, "arreglá el login\nmás texto que no va");
    i.get_mut(&id).unwrap().session_id = Some("s-1".into());
    i.last_open = Some(id.clone());
    i.save(&dir, proj).unwrap();

    let text = std::fs::read_to_string(index_path(&dir, proj)).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut top: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    top.sort();
    assert_eq!(top, ["chats", "last_open", "project", "version"]);
    let mut keys: Vec<_> = v["chats"][0].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["agent", "created", "id", "mode", "renamed", "session_id", "title", "updated", "worktree"]);
    assert!(!text.contains("más texto"), "no conversation text on disk");
    assert_eq!(ChatIndex::load(&dir, proj), i);
}

#[test]
fn broken_index_is_backed_up() {
    let dir = tmp("broken");
    let proj = Path::new(r"C:\p");
    let path = index_path(&dir, proj);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{not json").unwrap();
    let i = ChatIndex::load(&dir, proj);
    assert!(i.chats.is_empty());
    let mut bak = path.clone().into_os_string();
    bak.push(".bak");
    assert!(PathBuf::from(bak).exists());
}

#[test]
fn hash_is_stable_for_case_and_slashes() {
    let d = Path::new(r"C:\x");
    assert_eq!(index_path(d, Path::new(r"C:\Users\A\proj")), index_path(d, Path::new("c:/users/a/proj")));
    assert_eq!(index_path(d, Path::new(r"C:\Users\A\proj")), index_path(d, Path::new(r"C:\Users\A\proj\")));
    assert_ne!(index_path(d, Path::new(r"C:\a")), index_path(d, Path::new(r"C:\b")));
}

#[test]
fn title_is_first_line_cut_at_40() {
    assert_eq!(title_from("  \n  hola mundo  \notra"), "hola mundo");
    assert_eq!(title_from(""), "");
    let long = "ñ".repeat(50);
    let t = title_from(&long);
    assert_eq!(t.chars().count(), 40);
    assert!(t.ends_with('…'));
    assert_eq!(title_from(&"a".repeat(40)), "a".repeat(40));
}

#[test]
fn touch_moves_to_top() {
    let mut i = ChatIndex::default();
    let a = i.create(AgentKind::Claude, 1);
    let b = i.create(AgentKind::Claude, 2);
    assert_eq!(i.chats[0].id, b);
    i.touch(&a, 9);
    assert_eq!(i.chats[0].id, a);
    assert_eq!(i.chats[0].updated, 9);
    assert_ne!(a, b);
}

#[test]
fn remove_clears_last_open() {
    let mut i = ChatIndex::default();
    let a = i.create(AgentKind::Claude, 1);
    i.last_open = Some(a.clone());
    i.remove(&a);
    assert!(i.chats.is_empty());
    assert_eq!(i.last_open, None);
}

#[test]
fn rename_wins_over_first_message() {
    let mut i = ChatIndex::default();
    let a = i.create(AgentKind::Claude, 1);
    i.rename(&a, "Login");
    i.title_if_new(&a, "otra cosa");
    assert_eq!(i.get(&a).unwrap().title, "Login");
}

#[test]
fn dot_label_cases() {
    use zeus_app::model::chat::ChatDot;
    use zeus_app::ui::chat_list::dot_label;
    assert_eq!(dot_label(ChatDot::Idle, AgentKind::Claude), "Claude");
    assert_eq!(dot_label(ChatDot::Busy, AgentKind::Codex), "Codex");
    assert_eq!(dot_label(ChatDot::NeedsYou, AgentKind::Claude), "te necesita");
    assert_eq!(dot_label(ChatDot::Done, AgentKind::Claude), "listo");
    assert_eq!(dot_label(ChatDot::Error, AgentKind::Claude), "se cortó");
}

// 2-B.2 Task 2: the worktree (copy) a chat works in.

#[test]
fn detects_worktree_any_slash_case() {
    let root = Path::new(r"C:\Users\A\proj");
    assert_eq!(worktree_of(root, Path::new("c:/users/a/proj/.claude/worktrees/fix-login/src/a.ts")).as_deref(), Some(r".claude\worktrees\fix-login"));
    assert_eq!(worktree_of(root, Path::new(r"C:\Users\A\proj\.claude\worktrees\w1")).as_deref(), Some(r".claude\worktrees\w1"));
}

#[test]
fn outside_worktree_is_none() {
    let root = Path::new(r"C:\p");
    assert_eq!(worktree_of(root, Path::new(r"C:\p\src\a.ts")), None);
    assert_eq!(worktree_of(root, Path::new(r"C:\p\.claude\settings.json")), None);
    assert_eq!(worktree_of(root, Path::new(r"C:\otro\.claude\worktrees\w1\a.ts")), None);
}

#[test]
fn old_index_without_worktree_loads() {
    let dir = tmp("old");
    let proj = Path::new(r"C:\old");
    let path = index_path(&dir, proj);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"version":1,"project":"C:\\old","last_open":null,"chats":[{"id":"a","session_id":null,"agent":"Claude","title":"t","created":1,"updated":1}]}"#).unwrap();
    let i = ChatIndex::load(&dir, proj);
    assert_eq!(i.chats.len(), 1);
    assert_eq!(i.chats[0].worktree, None);
}

#[test]
fn prune_missing_worktrees() {
    let mut i = ChatIndex::default();
    let a = i.create(AgentKind::Claude, 1);
    let b = i.create(AgentKind::Claude, 2);
    i.get_mut(&a).unwrap().worktree = Some(r".claude\worktrees\w1".into());
    i.get_mut(&b).unwrap().worktree = Some(r".claude\worktrees\gone".into());
    prune_missing(&mut i, Path::new(r"C:\p"), &[PathBuf::from("c:/p/.claude/worktrees/w1")]);
    assert_eq!(i.get(&a).unwrap().worktree.as_deref(), Some(r".claude\worktrees\w1"));
    assert_eq!(i.get(&b).unwrap().worktree, None);
}

#[test]
fn row_label_shows_copy_branch_when_quiet() {
    use zeus_app::model::chat::ChatDot;
    use zeus_app::ui::chat_list::row_label;
    assert_eq!(row_label(ChatDot::Idle, AgentKind::Claude, Some("fix-login")), "🌳 fix-login");
    assert_eq!(row_label(ChatDot::NeedsYou, AgentKind::Claude, Some("fix-login")), "te necesita");
    assert_eq!(row_label(ChatDot::Idle, AgentKind::Claude, None), "Claude");
}

#[test]
fn session_is_saved_only_after_a_message() {
    let mut i = ChatIndex::default();
    let a = i.create(AgentKind::Claude, 1);
    assert!(!i.record_session(&a, "s-1", false), "an empty chat has no conversation in Claude Code yet");
    assert_eq!(i.get(&a).unwrap().session_id, None);
    assert!(i.record_session(&a, "s-1", true));
    assert_eq!(i.get(&a).unwrap().session_id.as_deref(), Some("s-1"));
    assert!(!i.record_session(&a, "s-1", true), "same id: nothing to save");
}
