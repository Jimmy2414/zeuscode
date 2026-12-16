//! Which chats keep a process (2-B Task 4).
use zeus_app::model::chat::ChatDot;
use zeus_app::model::sessions::*;

fn l(id: &str, dot: ChatDot, last: u64) -> LiveInfo {
    LiveInfo { id: id.into(), dot, last_activity: last }
}

#[test]
fn idle_closes_only_quiet_chats() {
    let live = [l("a", ChatDot::Busy, 0), l("b", ChatDot::NeedsYou, 0), l("c", ChatDot::Idle, 0), l("d", ChatDot::Done, 3100)];
    assert_eq!(idle_to_close(&live, 3600), vec!["c".to_string()]);
    assert!(idle_to_close(&live, 599).is_empty());
}

#[test]
fn room_when_under_limit() {
    assert_eq!(make_room(&[l("a", ChatDot::Busy, 0)], "x"), Ok(None));
}

#[test]
fn evicts_the_oldest_quiet_one() {
    let live = [l("a", ChatDot::Idle, 50), l("b", ChatDot::Busy, 1), l("c", ChatDot::Done, 10)];
    assert_eq!(make_room(&live, "x"), Ok(Some("c".into())));
}

#[test]
fn no_room_when_all_working() {
    let live = [l("a", ChatDot::Busy, 0), l("b", ChatDot::NeedsYou, 0), l("c", ChatDot::Busy, 0)];
    assert_eq!(make_room(&live, "x"), Err(()));
}

#[test]
fn wanted_already_live_needs_nothing() {
    let live = [l("a", ChatDot::Busy, 0), l("b", ChatDot::Busy, 0), l("c", ChatDot::Busy, 0)];
    assert_eq!(make_room(&live, "b"), Ok(None));
}
