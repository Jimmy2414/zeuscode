//! A JavaScript debugger for ZeusCode, like Visual Studio's: breakpoints, continue, step over /
//! into / out, the call stack and the variables of a paused frame. It runs `node --inspect-brk`
//! and talks Node's official inspector protocol (Chrome DevTools Protocol) over a WebSocket.
pub mod cdp;
pub mod session;

pub use cdp::{Frame, Var};
pub use session::{DebugEvent, DebugSession};
