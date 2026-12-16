//! One debug session: `node --inspect-brk=127.0.0.1:0 <file>`, the inspector WebSocket, and a
//! thread that serves commands and turns protocol messages into [`DebugEvent`]s.
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::cdp::{listening_url, path_to_url, paused_frames, variables, Frame, Var};

#[derive(Debug)]
pub enum DebugEvent {
    /// A line the program printed (stdout or stderr), without the inspector's own lines.
    Output(String),
    /// Stopped at a breakpoint or after a step; frames[0] is where.
    Paused { frames: Vec<Frame>, reason: String },
    Resumed,
    /// The answer to [`DebugSession::variables`].
    Variables { object: String, vars: Vec<Var> },
    /// The program ended (exit code when known). Nothing comes after it.
    Exited(Option<i32>),
    /// The session could not start or the inspector failed.
    Failed(String),
}

enum Cmd {
    Resume,
    StepOver,
    StepInto,
    StepOut,
    Variables(String),
    Breakpoint { path: PathBuf, line: u32, on: bool },
    Stop,
}

pub struct DebugSession {
    tx: Sender<Cmd>,
    pid: u32,
}

impl DebugSession {
    /// Debugs `file` with the `node` on PATH, stopping at `breakpoints` (1-based lines per file).
    pub fn launch_node(file: &Path, breakpoints: Vec<(PathBuf, Vec<u32>)>) -> io::Result<(DebugSession, Receiver<DebugEvent>)> {
        let mut cmd = Command::new("node");
        cmd.arg("--inspect-brk=127.0.0.1:0").arg(file);
        if let Some(dir) = file.parent() {
            cmd.current_dir(dir);
        }
        Self::launch(cmd, breakpoints)
    }

    /// Runs `cmd` (a node started with `--inspect-brk`), connects and serves it on a thread.
    pub fn launch(mut cmd: Command, breakpoints: Vec<(PathBuf, Vec<u32>)>) -> io::Result<(DebugSession, Receiver<DebugEvent>)> {
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        zeus_core::no_console_window(&mut cmd);
        let mut child = cmd.spawn()?;
        let pid = child.id();
        zeus_core::job::adopt(pid);
        let (ev_tx, ev_rx) = mpsc::channel();
        let (url_tx, url_rx) = mpsc::channel::<String>();
        // Set when node says the program ended and it waits for the debugger to leave.
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done_flag = finished.clone();
        if let Some(out) = child.stdout.take() {
            let tx = ev_tx.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    let _ = tx.send(DebugEvent::Output(line));
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let tx = ev_tx.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    if let Some(url) = listening_url(&line) {
                        let _ = url_tx.send(url);
                    } else if line.starts_with("Waiting for the debugger to disconnect") {
                        done_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                    } else if !line.starts_with("For help, see") && !line.starts_with("Debugger attached") && !line.starts_with("Waiting for the debugger") {
                        let _ = tx.send(DebugEvent::Output(line));
                    }
                }
            });
        }
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("zeus-debug".into()).spawn(move || run(child, url_rx, rx, ev_tx, breakpoints, finished))?;
        Ok((DebugSession { tx, pid }, ev_rx))
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }
    pub fn resume(&self) {
        let _ = self.tx.send(Cmd::Resume);
    }
    pub fn step_over(&self) {
        let _ = self.tx.send(Cmd::StepOver);
    }
    pub fn step_into(&self) {
        let _ = self.tx.send(Cmd::StepInto);
    }
    pub fn step_out(&self) {
        let _ = self.tx.send(Cmd::StepOut);
    }
    /// Asks for the variables inside `object` (a scope or an expandable value).
    pub fn variables(&self, object: &str) {
        let _ = self.tx.send(Cmd::Variables(object.to_string()));
    }
    /// Adds or removes a breakpoint while the program runs.
    pub fn set_breakpoint(&self, path: &Path, line: u32, on: bool) {
        let _ = self.tx.send(Cmd::Breakpoint { path: path.to_path_buf(), line, on });
    }
    /// Ends the program (its whole process tree).
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

impl Drop for DebugSession {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

struct Conn {
    ws: Socket,
    next: u64,
    /// Request id → what to do with its answer.
    pending: HashMap<u64, Pending>,
}

enum Pending {
    Variables(String),
    Breakpoint(PathBuf, u32),
    Ignore,
}

impl Conn {
    fn send(&mut self, method: &str, params: Value, then: Pending) -> Result<(), String> {
        self.next += 1;
        let id = self.next;
        self.pending.insert(id, then);
        self.ws.send(Message::text(json!({"id": id, "method": method, "params": params}).to_string())).map_err(|e| e.to_string())
    }
}

fn exit_code(child: &mut Child) -> Option<i32> {
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        if let Ok(Some(s)) = child.try_wait() {
            return s.code();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn run(
    mut child: Child,
    url_rx: Receiver<String>,
    cmds: Receiver<Cmd>,
    events: Sender<DebugEvent>,
    breakpoints: Vec<(PathBuf, Vec<u32>)>,
    finished: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    let pid = child.id();
    let url = match url_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(u) => u,
        Err(_) => {
            zeus_core::kill_tree(pid);
            let _ = events.send(DebugEvent::Failed("node no abrió el inspector".into()));
            let _ = events.send(DebugEvent::Exited(exit_code(&mut child)));
            return;
        }
    };
    let ws = match tungstenite::connect(url.as_str()) {
        Ok((ws, _)) => ws,
        Err(e) => {
            zeus_core::kill_tree(pid);
            let _ = events.send(DebugEvent::Failed(e.to_string()));
            let _ = events.send(DebugEvent::Exited(exit_code(&mut child)));
            return;
        }
    };
    if let MaybeTlsStream::Plain(s) = ws.get_ref() {
        let _ = s.set_read_timeout(Some(Duration::from_millis(40)));
    }
    let mut c = Conn { ws, next: 0, pending: HashMap::new() };
    let mut scripts: HashMap<String, String> = HashMap::new();
    // breakpoint (path, line) → its id in node, to remove it later.
    let mut bp_ids: HashMap<(PathBuf, u32), String> = HashMap::new();
    let mut started = false;
    let set_bp = |c: &mut Conn, path: &Path, line: u32| {
        c.send("Debugger.setBreakpointByUrl", json!({"url": path_to_url(path), "lineNumber": line.saturating_sub(1)}), Pending::Breakpoint(path.to_path_buf(), line))
    };
    let mut ok = c.send("Runtime.enable", json!({}), Pending::Ignore).and_then(|_| c.send("Debugger.enable", json!({}), Pending::Ignore));
    for (path, lines) in &breakpoints {
        for l in lines {
            ok = ok.and_then(|_| set_bp(&mut c, path, *l));
        }
    }
    ok = ok.and_then(|_| c.send("Runtime.runIfWaitingForDebugger", json!({}), Pending::Ignore));
    if let Err(e) = ok {
        let _ = events.send(DebugEvent::Failed(e));
    }
    loop {
        if finished.load(std::sync::atomic::Ordering::Relaxed) {
            // The program ran to its end: leave, so node can exit.
            let _ = c.ws.close(None);
            let _ = c.ws.flush();
            break;
        }
        match cmds.try_recv() {
            Ok(Cmd::Stop) | Err(TryRecvError::Disconnected) => {
                zeus_core::kill_tree(pid);
                let _ = events.send(DebugEvent::Exited(exit_code(&mut child)));
                return;
            }
            Ok(cmd) => {
                let r = match cmd {
                    Cmd::Resume => c.send("Debugger.resume", json!({}), Pending::Ignore),
                    Cmd::StepOver => c.send("Debugger.stepOver", json!({}), Pending::Ignore),
                    Cmd::StepInto => c.send("Debugger.stepInto", json!({}), Pending::Ignore),
                    Cmd::StepOut => c.send("Debugger.stepOut", json!({}), Pending::Ignore),
                    Cmd::Variables(obj) => c.send("Runtime.getProperties", json!({"objectId": obj, "ownProperties": true}), Pending::Variables(obj)),
                    Cmd::Breakpoint { path, line, on: true } => set_bp(&mut c, &path, line),
                    Cmd::Breakpoint { path, line, on: false } => match bp_ids.remove(&(path, line)) {
                        Some(id) => c.send("Debugger.removeBreakpoint", json!({"breakpointId": id}), Pending::Ignore),
                        None => Ok(()),
                    },
                    Cmd::Stop => unreachable!(),
                };
                if let Err(e) = r {
                    let _ = events.send(DebugEvent::Failed(e));
                }
            }
            Err(TryRecvError::Empty) => {}
        }
        match c.ws.read() {
            Ok(Message::Text(t)) => {
                let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                if let Some(id) = v["id"].as_u64() {
                    match c.pending.remove(&id) {
                        Some(Pending::Variables(object)) => {
                            let _ = events.send(DebugEvent::Variables { object, vars: variables(&v["result"]) });
                        }
                        Some(Pending::Breakpoint(path, line)) => {
                            if let Some(bid) = v["result"]["breakpointId"].as_str() {
                                bp_ids.insert((path, line), bid.to_string());
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                match v["method"].as_str() {
                    Some("Debugger.scriptParsed") => {
                        if let (Some(id), Some(url)) = (v["params"]["scriptId"].as_str(), v["params"]["url"].as_str()) {
                            scripts.insert(id.to_string(), url.to_string());
                        }
                    }
                    Some("Debugger.paused") => {
                        let reason = v["params"]["reason"].as_str().unwrap_or_default().to_string();
                        let hit = v["params"]["hitBreakpoints"].as_array().is_some_and(|h| !h.is_empty());
                        // --inspect-brk stops before the first line: go on to the real breakpoints.
                        if !started && !hit {
                            started = true;
                            let _ = c.send("Debugger.resume", json!({}), Pending::Ignore);
                            continue;
                        }
                        started = true;
                        let _ = events.send(DebugEvent::Paused { frames: paused_frames(&v["params"], &scripts), reason });
                    }
                    Some("Debugger.resumed") if started => {
                        let _ = events.send(DebugEvent::Resumed);
                    }
                    _ => {}
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    // The program ended (node closes the inspector when it exits).
    let code = exit_code(&mut child);
    if code.is_none() {
        zeus_core::kill_tree(pid);
    }
    let _ = events.send(DebugEvent::Exited(code));
}
