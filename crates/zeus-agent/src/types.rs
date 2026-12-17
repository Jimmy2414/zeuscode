//! Types shared between the ACP client and the UI.

use std::path::PathBuf;
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub path: PathBuf,
    pub old_text: Option<String>,
    pub new_text: String,
}

#[derive(Clone, Debug)]
pub struct ToolInfo {
    pub id: String,
    pub title: String,
    pub kind: ToolKind,
    pub status: ToolStatus,
    /// Command, query or text output.
    pub detail: String,
    pub diffs: Vec<FileDiff>,
}

#[derive(Clone, Debug)]
pub struct ToolUpdate {
    pub id: String,
    pub title: Option<String>,
    pub status: Option<ToolStatus>,
    pub detail: Option<String>,
    pub diffs: Vec<FileDiff>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

#[derive(Clone, Debug)]
pub struct PermOption {
    pub id: String,
    pub name: String,
    pub kind: PermKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionAnswer {
    Selected(String),
    Cancelled,
}

/// Handle to answer a permission request. Dropping it without calling
/// [`PermissionReply::answer`] closes the channel, and the receiving side
/// treats a closed channel as [`PermissionAnswer::Cancelled`].
#[derive(Debug)]
pub struct PermissionReply(oneshot::Sender<PermissionAnswer>);

impl PermissionReply {
    /// Creates the reply handle and the receiver the ACP client awaits.
    pub fn new() -> (PermissionReply, oneshot::Receiver<PermissionAnswer>) {
        let (tx, rx) = oneshot::channel();
        (PermissionReply(tx), rx)
    }

    pub fn answer(self, a: PermissionAnswer) {
        let _ = self.0.send(a);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    Cancelled,
    MaxTokens,
    Refusal,
    Other(String),
}

/// A `/` command the agent offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub hint: Option<String>,
}

/// A model the agent can use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

/// How [`crate::AgentHandle::start`] opens the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionStart {
    /// `session/new`.
    New,
    /// `session/load` of this session id: the history is replayed first.
    Load(String),
}

#[derive(Debug)]
pub enum AgentEvent {
    /// The session is open (new or loaded): its id, to save in the chat index. Before `Ready`.
    SessionStarted(String),
    /// Text of a user message replayed by `session/load`.
    UserText(String),
    /// `session/load` failed (for example the session no longer exists); the process ends, no `Died`.
    LoadFailed(String),
    /// How much of the context window the conversation uses (after each turn).
    Usage { used: u64, size: u64 },
    /// The models the agent offers and the one in use (its "model" session option).
    Models { current: String, options: Vec<ModelChoice> },
    Ready,
    Text(String),
    Thought(String),
    ToolCall(ToolInfo),
    ToolUpdate(ToolUpdate),
    Permission { tool: ToolInfo, options: Vec<PermOption>, reply: PermissionReply },
    TurnEnded(StopReason),
    /// Answer to a steer: `true` = the message went into the turn (or started one); `false` = the
    /// agent cannot take it now, so it should be sent when the turn ends.
    Steered(bool),
    /// The agent's `/` commands (`available_commands_update`).
    Commands(Vec<SlashCommand>),
    NeedsLogin,
    Died(String),
}

#[derive(Clone, Debug)]
pub enum PromptPart {
    Text(String),
    File { path: PathBuf, unsaved_text: Option<String> },
    Selection { path: PathBuf, first_line: u32, last_line: u32, text: String },
    /// A pasted screenshot: the image bytes and their MIME type.
    Image { mime: String, png: Vec<u8> },
}
