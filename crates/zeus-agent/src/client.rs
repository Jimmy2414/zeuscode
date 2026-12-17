//! The ACP client: one OS thread running a tokio `current_thread` runtime that owns the
//! connection to the adapter (crate `agent-client-protocol` 5.9, builder API; see
//! `docs/spikes/2026-12-14-spike-2a-acp.md`).
//!
//! Flow: `initialize` → `session/new {cwd, mcpServers: []}` → `session/set_mode "default"` →
//! [`AgentEvent::Ready`], then it serves [`AgentCmd`]s until `Shutdown` or the handle is dropped.
//! Handlers never await the UI: they map and send events, and return.
//!
//! Endings: `auth_required` (-32000) in the handshake → [`AgentEvent::NeedsLogin`] (never `Ready`);
//! the agent closing stdout (exit or crash, idle or mid-turn) → [`AgentEvent::Died`] with its exit
//! code; `Shutdown` or a dropped handle → no event. In every case the process tree is killed.

use std::io;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    AvailableCommandInput, CancelNotification, ClientCapabilities, ContentBlock, FileSystemCapabilities, InitializeRequest,
    LoadSessionRequest, NewSessionRequest, PermissionOption, PromptRequest, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome, SessionId, SessionNotification,
    SessionUpdate, SetSessionModeRequest, StopReason as AcpStopReason, TextContent, ToolCall, ToolCallContent,
    ToolCallStatus, ToolCallUpdate, ToolKind as AcpToolKind,
};
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, Client, ErrorCode, Lines};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::{oneshot, watch};

use crate::types::{
    AgentEvent, FileDiff, PermKind, PermOption, PermissionAnswer, PermissionReply, PromptPart, StopReason, ToolInfo,
    ToolKind, ToolStatus, ToolUpdate,
};
use crate::types::{ModelChoice, SessionStart, SlashCommand};
use agent_client_protocol::v1::schema::{SessionConfigKind, SessionConfigOption, SessionConfigSelectOptions, SetSessionConfigOptionRequest};

/// The Claude Code adapter's request to add a message to the running turn.
const STEER_METHOD: &str = "_session/steering";

/// One `session/prompt` until its turn ends, counted in `turns` (Shutdown waits for them).
async fn run_turn(
    cx: ConnectionTo<Agent>,
    events: Sender<AgentEvent>,
    turns: Arc<watch::Sender<usize>>,
    req: PromptRequest,
) -> Result<(), agent_client_protocol::Error> {
    turns.send_modify(|n| *n += 1);
    let result = cx.send_request(req).block_task().await;
    turns.send_modify(|n| *n = n.saturating_sub(1));
    match result {
        Ok(resp) => {
            let _ = events.send(AgentEvent::TurnEnded(map_stop(resp.stop_reason)));
        }
        // The agent is gone: `Died` follows, the turn ends there.
        Err(e) if agent_gone(&e) => {}
        Err(e) if e.code == ErrorCode::AUTH_REQUIRED => {
            // TurnEnded first: the UI's state must end in NeedsLogin. Cancelled,
            // so the chat adds no error notice on top of the login screen.
            let _ = events.send(AgentEvent::TurnEnded(StopReason::Cancelled));
            let _ = events.send(AgentEvent::NeedsLogin);
        }
        Err(e) => {
            let _ = events.send(AgentEvent::TurnEnded(StopReason::Other(error_text(&e))));
        }
    }
    Ok(())
}

/// The "model" session option as `Models` (None when the agent has no such option).
fn models_event(opts: &[SessionConfigOption]) -> Option<AgentEvent> {
    let o = opts.iter().find(|o| o.id.0.as_ref() == "model")?;
    let SessionConfigKind::Select(sel) = &o.kind else { return None };
    let list: Vec<_> = match &sel.options {
        SessionConfigSelectOptions::Ungrouped(v) => v.iter().collect(),
        SessionConfigSelectOptions::Grouped(g) => g.iter().flat_map(|g| g.options.iter()).collect(),
        _ => Vec::new(), // a list shape from a newer ACP: no picker rather than a wrong one
    };
    Some(AgentEvent::Models {
        current: sel.current_value.0.to_string(),
        options: list.into_iter().map(|m| ModelChoice { id: m.value.0.to_string(), name: m.name.clone(), description: m.description.clone() }).collect(),
    })
}

/// What the [`crate::AgentHandle`] asks the client thread to do.
#[derive(Debug)]
pub(crate) enum AgentCmd {
    Prompt(Vec<PromptPart>),
    /// A message for the turn that is running (`_session/steering`); with no turn, a normal prompt.
    Steer(Vec<PromptPart>),
    SetModel(String),
    SetMode(String),
    Cancel,
    Shutdown,
}

/// What the client keeps about the open session.
struct Session {
    id: SessionId,
    /// `agentCapabilities.promptCapabilities.embeddedContext` from `initialize`:
    /// whether the prompt may carry `resource` blocks (Task 4 uses it in `to_blocks`).
    embedded_ok: bool,
}

/// The open `session/request_permission` requests: one cancel signal per request whose answer
/// task is still waiting for the UI. `Cancel` (and `Shutdown`) fire them all, so each one is
/// answered `cancelled` even if the UI still holds its [`PermissionReply`].
#[derive(Clone, Default)]
struct PendingPermissions(Arc<Mutex<Vec<oneshot::Sender<()>>>>);

impl PendingPermissions {
    /// Registers a new open request and returns the signal its answer task waits on.
    fn open(&self) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|s| !s.is_closed()); // drop the ones already answered
        list.push(tx);
        rx
    }

    /// Whether some request still waits for its answer.
    fn any_open(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|s| !s.is_closed())
    }

    /// Answers every open request `cancelled`.
    fn cancel_all(&self) {
        let list = std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()));
        for s in list {
            let _ = s.send(());
        }
    }
}

/// How the connection ended without an error of its own.
enum End {
    /// `Shutdown` was asked or the handle was dropped: no event.
    Shutdown,
    /// The agent needs `/login` (`auth_required`, -32000): `NeedsLogin` was already sent.
    NeedsLogin,
    /// The agent closed its stdout (it exited or crashed): `Died("<exit code>")`.
    AgentClosed,
    /// `session/load` failed: `LoadFailed` was already sent.
    LoadFailed,
}

/// How long the client waits for the agent to exit after its stdout closed.
const EXIT_WAIT: Duration = Duration::from_secs(2);
/// On `Shutdown`, how long the cancel and the `cancelled` permission answers get to reach the
/// agent (the running turn ending proves they did) before the process is killed.
const SHUTDOWN_FLUSH: Duration = Duration::from_millis(800);

/// Body of the client thread. Owns the child process; on the way out it kills the whole process
/// tree (`node` → `claude`) if it is still running.
pub(crate) fn run(
    mut child: Child,
    cwd: PathBuf,
    start: SessionStart,
    cmds: UnboundedReceiver<AgentCmd>,
    events: Sender<AgentEvent>,
) {
    let pid = child.id();
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = events.send(AgentEvent::Died(e.to_string()));
            end_process(&mut child, pid);
            return;
        }
    };
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let result = rt.block_on(async {
        let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
            return Err(agent_client_protocol::Error::internal_error().data("stdin/stdout not piped"));
        };
        connect(stdin, stdout, cwd, start, cmds, events.clone()).await
    });
    match result {
        Ok(End::Shutdown | End::NeedsLogin | End::LoadFailed) => {
            rt.shutdown_timeout(Duration::from_millis(200));
            end_process(&mut child, pid);
        }
        Ok(End::AgentClosed) => {
            rt.shutdown_timeout(Duration::from_millis(200));
            let code = exit_code(&mut child, pid);
            let _ = events.send(AgentEvent::Died(code));
        }
        Err(e) => {
            rt.shutdown_timeout(Duration::from_millis(200));
            // A transport error usually means the agent is gone: report its exit code if it exited.
            match wait_exit(&mut child, Duration::from_millis(300)) {
                Some(code) => {
                    let _ = events.send(AgentEvent::Died(code));
                }
                None => {
                    let _ = events.send(AgentEvent::Died(error_text(&e)));
                    end_process(&mut child, pid);
                }
            }
        }
    }
}

/// Kills the process tree if the child is still running, then reaps it.
fn end_process(child: &mut Child, pid: u32) {
    // Only while it runs: once reaped, the pid may belong to another process.
    if let Ok(None) = child.try_wait() {
        zeus_core::kill_tree(pid);
    }
    let _ = child.wait();
}

/// The child's exit code as text, or `None` if it is still running after `wait`.
fn wait_exit(child: &mut Child, wait: Duration) -> Option<String> {
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().map_or_else(|| "?".into(), |c| c.to_string())),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => return None,
            Err(_) => return Some("?".into()),
        }
    }
}

/// The exit code after the agent closed its stdout. An agent that closed stdout but keeps
/// running is killed, and the code is the one it got.
fn exit_code(child: &mut Child, pid: u32) -> String {
    if let Some(code) = wait_exit(child, EXIT_WAIT) {
        return code;
    }
    zeus_core::kill_tree(pid);
    wait_exit(child, EXIT_WAIT).unwrap_or_else(|| "?".into())
}

/// `initialize` client capabilities: no fs, no terminal, `_meta["terminal-auth"] = true`.
fn client_capabilities() -> ClientCapabilities {
    let mut meta = serde_json::Map::new();
    meta.insert("terminal-auth".into(), serde_json::Value::Bool(true));
    ClientCapabilities::new()
        .fs(FileSystemCapabilities::new().read_text_file(false).write_text_file(false))
        .terminal(false)
        .meta(meta)
}

async fn connect(
    stdin: std::process::ChildStdin,
    stdout: std::process::ChildStdout,
    cwd: PathBuf,
    start: SessionStart,
    mut cmds: UnboundedReceiver<AgentCmd>,
    events: Sender<AgentEvent>,
) -> Result<End, agent_client_protocol::Error> {
    let to_acp = |e: io::Error| agent_client_protocol::Error::internal_error().data(e.to_string());
    let stdin = tokio::process::ChildStdin::from_std(stdin).map_err(to_acp)?;
    let stdout = tokio::process::ChildStdout::from_std(stdout).map_err(to_acp)?;

    // Newline-delimited JSON-RPC over the child's stdio.
    let incoming = futures::stream::unfold(BufReader::new(stdout).lines(), |mut lines| async move {
        match lines.next_line().await {
            Ok(Some(line)) => Some((Ok(line), lines)),
            Ok(None) => None,
            Err(e) => Some((Err(e), lines)),
        }
    });
    let outgoing = futures::sink::unfold(stdin, |mut w, line: String| async move {
        w.write_all(line.as_bytes()).await?;
        w.write_all(b"\n").await?;
        w.flush().await?;
        Ok::<_, io::Error>(w)
    });
    let transport = Lines::new(Box::pin(outgoing), Box::pin(incoming));

    let on_update = events.clone();
    let on_permission = events.clone();
    let pending = PendingPermissions::default();
    let pending_in_handler = pending.clone();
    Client
        .v1()
        .name("zeuscode")
        .on_receive_notification(
            async move |n: SessionNotification, _cx| {
                if let Some(ev) = map_update(n.update) {
                    let _ = on_update.send(ev);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: RequestPermissionRequest, responder, cx: ConnectionTo<Agent>| {
                // Never await the user here: the dispatch loop waits for this handler, so the
                // answer is awaited in a spawned task that then responds.
                let (reply, answer) = PermissionReply::new();
                let cancelled = pending_in_handler.open();
                let tool = tool_info_from_update(req.tool_call);
                let options = perm_options(req.options);
                let _ = on_permission.send(AgentEvent::Permission { tool, options, reply });
                cx.spawn(async move {
                    let outcome = tokio::select! {
                        biased; // a cancel wins over an answer that arrives in the same instant
                        _ = cancelled => RequestPermissionOutcome::Cancelled,
                        a = answer => match a {
                            Ok(PermissionAnswer::Selected(id)) => {
                                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id))
                            }
                            // Cancelled, or the reply was dropped unanswered.
                            Ok(PermissionAnswer::Cancelled) | Err(_) => RequestPermissionOutcome::Cancelled,
                        },
                    };
                    responder.respond(RequestPermissionResponse::new(outcome))
                })?;
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
            // The handshake runs against the command channel: dropping the handle (or Shutdown)
            // while the agent never answers ends the thread. Other commands wait for Ready.
            let loading = matches!(start, SessionStart::Load(_));
            let handshake = handshake(&cx, cwd, start, &events);
            tokio::pin!(handshake);
            let mut queued = VecDeque::new();
            let opened = loop {
                tokio::select! {
                    r = &mut handshake => break r,
                    c = cmds.recv() => match c {
                        None | Some(AgentCmd::Shutdown) => return Ok(End::Shutdown),
                        Some(c) => queued.push_back(c),
                    },
                }
            };
            let session = match opened {
                Ok(s) => s,
                Err(e) if e.err.code == ErrorCode::AUTH_REQUIRED => {
                    let _ = events.send(AgentEvent::NeedsLogin);
                    return Ok(End::NeedsLogin);
                }
                Err(e) if agent_gone(&e.err) => return Ok(End::AgentClosed),
                Err(e) if loading && e.stage == Stage::Load => {
                    let _ = events.send(AgentEvent::LoadFailed(error_text(&e.err)));
                    return Ok(End::LoadFailed);
                }
                Err(e) => return Err(e.err),
            };
            let _ = events.send(AgentEvent::Ready);

            // Turns in flight, so Shutdown can wait (bounded) for the cancel to land.
            let (turns, mut turns_rx) = watch::channel(0usize);
            let turns = Arc::new(turns);
            loop {
                let cmd = match queued.pop_front() {
                    Some(c) => c,
                    None => tokio::select! {
                        c = cmds.recv() => c.unwrap_or(AgentCmd::Shutdown), // dropped handle = Shutdown
                        // Clean EOF: the agent exited, even while idle.
                        _ = cx.incoming_closed() => return Ok(End::AgentClosed),
                    },
                };
                match cmd {
                    AgentCmd::Prompt(parts) => {
                        let req = PromptRequest::new(session.id.clone(), prompt_blocks(&parts, session.embedded_ok));
                        // Spawned so Cancel and permissions are served while the turn runs.
                        cx.spawn(run_turn(cx.clone(), events.clone(), turns.clone(), req))?;
                    }
                    AgentCmd::Steer(parts) => {
                        let blocks = prompt_blocks(&parts, session.embedded_ok);
                        let params = serde_json::json!({
                            "sessionId": session.id.0.as_ref(),
                            "prompt": blocks,
                            "_meta": { "steering": { "idleBehavior": "promptRequired" } },
                        });
                        let sid = session.id.clone();
                        let (cx2, events, turns) = (cx.clone(), events.clone(), turns.clone());
                        cx.spawn(async move {
                            let outcome = match agent_client_protocol::UntypedMessage::new(STEER_METHOD, params) {
                                Ok(msg) => cx2.send_request(msg).block_task().await.ok(),
                                Err(_) => None,
                            };
                            match outcome.as_ref().and_then(|v| v["outcome"].as_str()) {
                                // Claude Code took it into the running turn.
                                Some("injected") => {
                                    let _ = events.send(AgentEvent::Steered(true));
                                }
                                // The turn had just ended: it goes as a new one.
                                Some("promptRequired") => {
                                    let _ = events.send(AgentEvent::Steered(true));
                                    run_turn(cx2, events, turns, PromptRequest::new(sid, blocks)).await?;
                                }
                                // An adapter without steering (or an error): the UI waits for the turn to end.
                                _ => {
                                    let _ = events.send(AgentEvent::Steered(false));
                                }
                            }
                            Ok(())
                        })?;
                    }
                    AgentCmd::SetMode(mode) => {
                        // "auto" (Claude Code approves what is safe) is missing where the account or a
                        // policy turns it off: then edits go without asking, commands still ask.
                        let fallback = (mode == "auto").then(|| SetSessionModeRequest::new(session.id.clone(), "acceptEdits".to_string()));
                        let req = SetSessionModeRequest::new(session.id.clone(), mode);
                        let cx2 = cx.clone();
                        cx.spawn(async move {
                            if cx2.send_request(req).block_task().await.is_err() {
                                if let Some(f) = fallback {
                                    let _ = cx2.send_request(f).block_task().await;
                                }
                            }
                            Ok(())
                        })?;
                    }
                    AgentCmd::SetModel(value) => {
                        let req: Result<SetSessionConfigOptionRequest, _> = serde_json::from_value(serde_json::json!({
                            "sessionId": session.id.0.as_ref(), "configId": "model", "value": value,
                        }));
                        if let Ok(req) = req {
                            let (cx2, events) = (cx.clone(), events.clone());
                            cx.spawn(async move {
                                if let Ok(resp) = cx2.send_request(req).block_task().await {
                                    if let Some(ev) = models_event(&resp.config_options) {
                                        let _ = events.send(ev);
                                    }
                                }
                                Ok(())
                            })?;
                        }
                    }
                    AgentCmd::Cancel => {
                        // ACP: after session/cancel the client answers every pending permission `cancelled`.
                        cx.send_notification(CancelNotification::new(session.id.clone()))?;
                        pending.cancel_all();
                    }
                    AgentCmd::Shutdown => {
                        // Cancel the turn and answer the open permissions `cancelled`, then let
                        // them reach the agent: the turn ending shows they did (bounded wait).
                        if *turns_rx.borrow() > 0 || pending.any_open() {
                            let _ = cx.send_notification(CancelNotification::new(session.id.clone()));
                            pending.cancel_all();
                            let _ = tokio::time::timeout(SHUTDOWN_FLUSH, turns_rx.wait_for(|n| *n == 0)).await;
                        }
                        return Ok(End::Shutdown);
                    }
                }
            }
        })
        .await
}

/// Which handshake request failed: only a `session/load` error becomes `LoadFailed`.
#[derive(PartialEq, Eq)]
enum Stage {
    Other,
    Load,
}

struct HandshakeError {
    stage: Stage,
    err: agent_client_protocol::Error,
}

impl From<agent_client_protocol::Error> for HandshakeError {
    fn from(err: agent_client_protocol::Error) -> Self {
        HandshakeError { stage: Stage::Other, err }
    }
}

/// `initialize` → `session/new {cwd, mcpServers: []}` or `session/load {sessionId, cwd, mcpServers: []}`
/// → [`AgentEvent::SessionStarted`] → `session/set_mode "default"`. During a load the adapter replays
/// the history as `session/update`s before it answers; those go out as usual events.
async fn handshake(
    cx: &ConnectionTo<Agent>,
    cwd: PathBuf,
    start: SessionStart,
    events: &Sender<AgentEvent>,
) -> Result<Session, HandshakeError> {
    let init = cx
        .send_request(InitializeRequest::new(ProtocolVersion::V1).client_capabilities(client_capabilities()))
        .block_task()
        .await?;
    let (id, config) = match start {
        SessionStart::New => {
            let r = cx.send_request(NewSessionRequest::new(cwd)).block_task().await?;
            (r.session_id, r.config_options)
        }
        SessionStart::Load(id) => {
            let id = SessionId::new(id);
            let r = cx
                .send_request(LoadSessionRequest::new(id.clone(), cwd))
                .block_task()
                .await
                .map_err(|err| HandshakeError { stage: Stage::Load, err })?;
            (id, r.config_options)
        }
    };
    let _ = events.send(AgentEvent::SessionStarted(id.0.to_string()));
    if let Some(ev) = config.as_deref().and_then(models_event) {
        let _ = events.send(ev);
    }
    let session = Session { id, embedded_ok: init.agent_capabilities.prompt_capabilities.embedded_context };
    cx.send_request(SetSessionModeRequest::new(session.id.clone(), "default")).block_task().await?;
    Ok(session)
}

/// The text a person should see for an error. The adapter puts the human text in `data` and a
/// generic `message` ("Internal error"), for example at the usage limit.
fn error_text(e: &agent_client_protocol::Error) -> String {
    match &e.data {
        Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s.clone(),
        Some(serde_json::Value::String(_)) | Some(serde_json::Value::Null) | None => e.message.clone(),
        Some(data) => format!("{}: {data}", e.message),
    }
}

/// The request failed because the agent closed the connection (exited or crashed).
fn agent_gone(e: &agent_client_protocol::Error) -> bool {
    agent_client_protocol::is_incoming_transport_closed(e) || agent_client_protocol::is_connection_terminated(e)
}

/// The prompt's content blocks, from [`crate::prompt::to_blocks`]. A block the crate's type rejects
/// is sent as a text block instead of being dropped.
fn prompt_blocks(parts: &[PromptPart], embedded_ok: bool) -> Vec<ContentBlock> {
    crate::prompt::to_blocks(parts, embedded_ok)
        .into_iter()
        .map(|v| {
            serde_json::from_value::<ContentBlock>(v.clone())
                .unwrap_or_else(|_| ContentBlock::Text(TextContent::new(v.to_string())))
        })
        .collect()
}

/// One `session/update` → at most one event. Kinds not mapped (plan, usage, …) are dropped.
/// A `tool_call_update` is passed on even for an id never seen; the chat model ignores those.
fn map_update(update: SessionUpdate) -> Option<AgentEvent> {
    match update {
        SessionUpdate::UserMessageChunk(chunk) => match chunk.content {
            ContentBlock::Text(t) => Some(AgentEvent::UserText(t.text)),
            _ => None,
        },
        SessionUpdate::AgentMessageChunk(chunk) => match chunk.content {
            ContentBlock::Text(t) => Some(AgentEvent::Text(t.text)),
            _ => None,
        },
        SessionUpdate::AgentThoughtChunk(chunk) => match chunk.content {
            ContentBlock::Text(t) => Some(AgentEvent::Thought(t.text)),
            _ => None,
        },
        SessionUpdate::ToolCall(call) => Some(AgentEvent::ToolCall(tool_info(call))),
        SessionUpdate::ToolCallUpdate(update) => Some(AgentEvent::ToolUpdate(tool_update(update))),
        SessionUpdate::ConfigOptionUpdate(u) => models_event(&u.config_options),
        SessionUpdate::UsageUpdate(u) => Some(AgentEvent::Usage { used: u.used, size: u.size }),
        SessionUpdate::AvailableCommandsUpdate(u) => Some(AgentEvent::Commands(
            u.available_commands
                .into_iter()
                .map(|c| SlashCommand {
                    name: c.name,
                    description: c.description,
                    hint: match c.input {
                        Some(AvailableCommandInput::Unstructured(i)) => Some(i.hint),
                        _ => None,
                    },
                })
                .collect(),
        )),
        _ => None,
    }
}

fn map_kind(kind: AcpToolKind) -> ToolKind {
    match kind {
        AcpToolKind::Read => ToolKind::Read,
        AcpToolKind::Edit => ToolKind::Edit,
        AcpToolKind::Delete => ToolKind::Delete,
        AcpToolKind::Move => ToolKind::Move,
        AcpToolKind::Search => ToolKind::Search,
        AcpToolKind::Execute => ToolKind::Execute,
        AcpToolKind::Think => ToolKind::Think,
        AcpToolKind::Fetch => ToolKind::Fetch,
        _ => ToolKind::Other, // other, switch_mode and future kinds
    }
}

fn map_status(status: ToolCallStatus) -> ToolStatus {
    match status {
        ToolCallStatus::InProgress => ToolStatus::InProgress,
        ToolCallStatus::Completed => ToolStatus::Completed,
        ToolCallStatus::Failed => ToolStatus::Failed,
        _ => ToolStatus::Pending,
    }
}

/// The `diff` items of a tool's content.
fn diffs(content: &[ToolCallContent]) -> Vec<FileDiff> {
    content
        .iter()
        .filter_map(|c| match c {
            ToolCallContent::Diff(d) => {
                Some(FileDiff { path: d.path.clone(), old_text: d.old_text.clone(), new_text: d.new_text.clone() })
            }
            _ => None,
        })
        .collect()
}

/// The tool's `detail`: for Execute, `rawInput.command` first; then the text of its `content`
/// items, one per line. `None` when there is neither.
fn detail(kind: Option<AcpToolKind>, raw_input: Option<&serde_json::Value>, content: &[ToolCallContent]) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if kind == Some(AcpToolKind::Execute) {
        if let Some(cmd) = raw_input.and_then(|v| v.get("command")).and_then(|c| c.as_str()) {
            parts.push(cmd);
        }
    }
    for c in content {
        if let ToolCallContent::Content(c) = c {
            if let ContentBlock::Text(t) = &c.content {
                parts.push(&t.text);
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn tool_info(call: ToolCall) -> ToolInfo {
    ToolInfo {
        id: call.tool_call_id.0.to_string(),
        detail: detail(Some(call.kind), call.raw_input.as_ref(), &call.content).unwrap_or_default(),
        diffs: diffs(&call.content),
        title: call.title,
        kind: map_kind(call.kind),
        status: map_status(call.status),
    }
}

fn tool_update(update: ToolCallUpdate) -> ToolUpdate {
    let f = update.fields;
    let content = f.content.unwrap_or_default();
    ToolUpdate {
        id: update.tool_call_id.0.to_string(),
        title: f.title,
        status: f.status.map(map_status),
        detail: detail(f.kind, f.raw_input.as_ref(), &content),
        diffs: diffs(&content),
    }
}

/// The tool inside a `session/request_permission` (a `ToolCallUpdate`: every field optional).
fn tool_info_from_update(update: ToolCallUpdate) -> ToolInfo {
    let f = update.fields;
    let content = f.content.unwrap_or_default();
    ToolInfo {
        id: update.tool_call_id.0.to_string(),
        title: f.title.unwrap_or_default(),
        kind: f.kind.map(map_kind).unwrap_or(ToolKind::Other),
        status: f.status.map(map_status).unwrap_or(ToolStatus::Pending),
        detail: detail(f.kind, f.raw_input.as_ref(), &content).unwrap_or_default(),
        diffs: diffs(&content),
    }
}

/// The option kinds ZeusCode knows, by ACP wire name. Any other kind gives `None`, and that
/// option is dropped: it must never pass as another kind (for example as the default "Rechazar"),
/// because the agent may treat it as an allow.
fn perm_kind(wire: &str) -> Option<PermKind> {
    match wire {
        "allow_once" => Some(PermKind::AllowOnce),
        "allow_always" => Some(PermKind::AllowAlways),
        "reject_once" => Some(PermKind::RejectOnce),
        "reject_always" => Some(PermKind::RejectAlways),
        _ => None,
    }
}

/// The request's options in the agent's order, without the ones of an unknown kind.
/// (With crate 5.9 an unknown kind already makes the crate refuse the whole request with
/// -32602; this mapping matters once a crate upgrade adds a variant.)
fn perm_options(options: Vec<PermissionOption>) -> Vec<PermOption> {
    options
        .into_iter()
        .filter_map(|o| {
            let wire = serde_json::to_value(o.kind).ok()?;
            let kind = perm_kind(wire.as_str()?)?;
            Some(PermOption { id: o.option_id.0.to_string(), name: o.name, kind })
        })
        .collect()
}

fn map_stop(reason: AcpStopReason) -> StopReason {
    match reason {
        AcpStopReason::EndTurn => StopReason::EndTurn,
        AcpStopReason::Cancelled => StopReason::Cancelled,
        AcpStopReason::MaxTokens => StopReason::MaxTokens,
        AcpStopReason::Refusal => StopReason::Refusal,
        other => StopReason::Other(format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_client_protocol::v1::schema::PermissionOptionKind;

    #[test]
    fn known_option_kinds_map_by_wire_name() {
        assert_eq!(perm_kind("allow_once"), Some(PermKind::AllowOnce));
        assert_eq!(perm_kind("allow_always"), Some(PermKind::AllowAlways));
        assert_eq!(perm_kind("reject_once"), Some(PermKind::RejectOnce));
        assert_eq!(perm_kind("reject_always"), Some(PermKind::RejectAlways));
    }

    #[test]
    fn unknown_option_kind_is_dropped_not_rejectonce() {
        assert_eq!(perm_kind("allow_for_session"), None);
        assert_eq!(perm_kind(""), None);
    }

    #[test]
    fn error_text_prefers_data_text() {
        let e = agent_client_protocol::Error::internal_error().data("You've hit your limit");
        assert_eq!(error_text(&e), "You've hit your limit");
        let e = agent_client_protocol::Error::internal_error().data(serde_json::json!({"x": 1}));
        assert_eq!(error_text(&e), format!("{}: {{\"x\":1}}", e.message));
        let e = agent_client_protocol::Error::internal_error();
        assert_eq!(error_text(&e), e.message);
        let e = agent_client_protocol::Error::internal_error().data("  ");
        assert_eq!(error_text(&e), e.message);
    }

    #[test]
    fn perm_options_keep_known_kinds_in_order() {
        let opts = vec![
            PermissionOption::new("a", "Always", PermissionOptionKind::AllowAlways),
            PermissionOption::new("r", "Reject", PermissionOptionKind::RejectOnce),
        ];
        let got: Vec<(String, PermKind)> = perm_options(opts).into_iter().map(|o| (o.id, o.kind)).collect();
        assert_eq!(got, [("a".to_string(), PermKind::AllowAlways), ("r".to_string(), PermKind::RejectOnce)]);
    }
}
