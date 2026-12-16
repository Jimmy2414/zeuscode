//! ZeusCode agent layer: the ACP client thread, shared types, adapter setup paths and line diff. GPUI-free.

mod client;
pub mod diff;
pub mod prompt;
mod handle;
pub mod setup;
pub mod types;

pub use handle::AgentHandle;
