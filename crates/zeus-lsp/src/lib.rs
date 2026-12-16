//! Language servers started on demand and stopped when idle.
pub mod client;
pub mod document;
pub mod jsonrpc;
mod manager;
mod servers;
mod specs;

pub use manager::{Clock, LspManager, ProcessSpawner, Spawner, SystemClock, DEFAULT_IDLE};
pub use servers::{find_tools, ToolPaths};
pub use specs::{language_for, spec_for, starts_lazily, LanguageId, ServerSpec};
