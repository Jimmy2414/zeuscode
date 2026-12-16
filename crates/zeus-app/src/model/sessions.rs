//! Which chats keep an agent process: at most [`MAX_LIVE`], and the quiet ones close after
//! [`IDLE_CLOSE_SECS`]. A chat that is working or waiting for you is never closed.
use crate::model::chat::ChatDot;

pub const MAX_LIVE: usize = 3;
pub const IDLE_CLOSE_SECS: u64 = 600;

#[derive(Clone, Debug)]
pub struct LiveInfo {
    pub id: String,
    pub dot: ChatDot,
    pub last_activity: u64,
}

fn working(l: &LiveInfo) -> bool {
    matches!(l.dot, ChatDot::Busy | ChatDot::NeedsYou)
}

/// Live chats to stop now: quiet for at least [`IDLE_CLOSE_SECS`] and not working.
pub fn idle_to_close(live: &[LiveInfo], now: u64) -> Vec<String> {
    live.iter()
        .filter(|l| !working(l) && now.saturating_sub(l.last_activity) >= IDLE_CLOSE_SECS)
        .map(|l| l.id.clone())
        .collect()
}

/// To start `wanted`: `Ok(None)` = there is room (or it already runs); `Ok(Some(id))` = stop that
/// quiet chat first (the one quiet the longest); `Err(())` = every live chat is working.
#[allow(clippy::result_unit_err)]
pub fn make_room(live: &[LiveInfo], wanted: &str) -> Result<Option<String>, ()> {
    if live.iter().any(|l| l.id == wanted) || live.len() < MAX_LIVE {
        return Ok(None);
    }
    live.iter().filter(|l| !working(l)).min_by_key(|l| l.last_activity).map(|l| Some(l.id.clone())).ok_or(())
}
