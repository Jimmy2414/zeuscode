//! [`AgentHandle`]: the UI's side of the ACP client thread.

use std::io;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::client::{self, AgentCmd};
use crate::types::{AgentEvent, PromptPart, SessionStart};

/// Upper bound for [`AgentHandle::shutdown`].
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Owns the adapter process and the thread that talks ACP to it.
/// Events come out through the `Receiver` returned by [`AgentHandle::start`].
/// Dropping the handle without [`AgentHandle::shutdown`] ends the thread and kills the process
/// tree too, without blocking (also while the handshake still waits for the agent).
pub struct AgentHandle {
    cmds: UnboundedSender<AgentCmd>,
    pid: u32,
    thread: JoinHandle<()>,
}

impl AgentHandle {
    /// Spawns `cmd` (stdin/stdout must be piped; stderr piped is drained and dropped), puts it in
    /// ZeusCode's job, and starts the client thread. The session cwd is `cmd`'s current dir.
    /// [`AgentEvent::Ready`] arrives once the session is open in mode `default`; with
    /// [`SessionStart::Load`] the replayed history comes first.
    pub fn start(mut cmd: Command, start: SessionStart) -> io::Result<(AgentHandle, Receiver<AgentEvent>)> {
        let cwd = match cmd.get_current_dir() {
            Some(dir) => dir.to_path_buf(),
            None => std::env::current_dir()?,
        };
        let mut child = cmd.spawn()?;
        let pid = child.id();
        zeus_core::job::adopt(pid);
        if child.stdin.is_none() || child.stdout.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "agent stdin/stdout must be piped"));
        }
        if let Some(mut stderr) = child.stderr.take() {
            // Drained so the pipe never fills and blocks the agent.
            std::thread::Builder::new().name("zeus-agent-stderr".into()).spawn(move || {
                let _ = io::copy(&mut stderr, &mut io::sink());
            })?;
        }
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let thread = match std::thread::Builder::new()
            .name("zeus-agent-acp".into())
            .spawn(move || client::run(child, cwd, start, cmd_rx, ev_tx))
        {
            Ok(t) => t,
            Err(e) => {
                zeus_core::kill_tree(pid);
                return Err(e);
            }
        };
        Ok((AgentHandle { cmds: cmd_tx, pid, thread }, ev_rx))
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Sends a prompt; the turn's events follow, ending with [`AgentEvent::TurnEnded`].
    pub fn prompt(&self, parts: Vec<PromptPart>) {
        let _ = self.cmds.send(AgentCmd::Prompt(parts));
    }

    /// A message while Claude works: it joins the running turn, like typing in Claude Code's
    /// terminal. [`AgentEvent::Steered`] says whether it went in.
    pub fn steer(&self, parts: Vec<PromptPart>) {
        let _ = self.cmds.send(AgentCmd::Steer(parts));
    }

    /// Switches Claude Code's session mode (`default`, or `plan`, which cannot edit files).
    pub fn set_mode(&self, mode: &str) {
        let _ = self.cmds.send(AgentCmd::SetMode(mode.to_string()));
    }

    /// Switches the session's model (`session/set_config_option` "model"); `Models` follows.
    pub fn set_model(&self, id: &str) {
        let _ = self.cmds.send(AgentCmd::SetModel(id.to_string()));
    }

    /// Sends `session/cancel`; the running turn ends with `TurnEnded(Cancelled)`.
    pub fn cancel(&self) {
        let _ = self.cmds.send(AgentCmd::Cancel);
    }

    /// Ends the agent cleanly: cancels the running turn and answers every open permission
    /// `cancelled`, gives those a moment (bounded) to reach the agent, kills the process tree
    /// (`node` → `claude`) and joins the client thread. Returns within [`SHUTDOWN_TIMEOUT`];
    /// no event is sent after it.
    ///
    /// **Blocks the caller** (it waits for the agent, runs `taskkill` and joins a thread): the UI
    /// must call it off the UI thread, for example from a background task.
    pub fn shutdown(self) {
        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        let _ = self.cmds.send(AgentCmd::Shutdown);
        // The thread flushes the cancel, then kills the tree itself; force it if it is stuck.
        let kill_at = deadline - Duration::from_millis(1000);
        let mut killed = false;
        while !self.thread.is_finished() && Instant::now() < deadline {
            if !killed && Instant::now() >= kill_at {
                zeus_core::kill_tree(self.pid);
                killed = true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.thread.is_finished() {
            let _ = self.thread.join();
        } else {
            zeus_core::kill_tree(self.pid); // the thread is left to end on its own
        }
    }
}
