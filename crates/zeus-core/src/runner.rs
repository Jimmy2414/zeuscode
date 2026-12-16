use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// Output of a finished command. Line endings are normalized to `\n`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CmdOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolError {
    #[error("tool not found: {0}")]
    ToolMissing(String),
    #[error("i/o error: {0}")]
    Io(String),
}

impl ToolError {
    /// Text for the user, in their language.
    pub fn message(&self, lang: crate::Lang) -> String {
        match self {
            ToolError::ToolMissing(tool) => crate::tf(lang, "tool.missing", &[("tool", tool)]),
            ToolError::Io(detail) => crate::tf(lang, "tool.io", &[("detail", detail)]),
        }
    }
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<CmdOutput, ToolError>;

    /// Like `run`, with extra environment variables on top of the inherited ones.
    fn run_env(&self, program: &str, args: &[String], cwd: Option<&Path>, env: &[(&str, &str)]) -> Result<CmdOutput, ToolError> {
        let _ = env;
        self.run(program, args, cwd)
    }
}

/// A shell running `line`: `cmd /C` on Windows (raw, so quotes reach cmd.exe as written),
/// `sh -c` elsewhere.
pub fn shell_command(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut cmd = Command::new("cmd");
        cmd.raw_arg(format!("/C {line}"));
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(line);
        cmd
    }
}

/// Child processes must not flash a console window behind the GUI.
pub fn no_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Stops a process and all its children (`taskkill /T /F`): `cmd /C …` and language servers spawn children.
pub fn kill_tree(pid: u32) {
    let mut cmd = Command::new("taskkill");
    cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
    no_console_window(&mut cmd);
    let _ = cmd.output();
}

fn normalize(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Runs real processes. Looks for the program in `tool_dirs` first, then in `PATH`.
#[derive(Debug, Clone, Default)]
pub struct SystemRunner {
    pub tool_dirs: Vec<PathBuf>,
}

impl SystemRunner {
    fn resolve(&self, program: &str) -> PathBuf {
        for dir in &self.tool_dirs {
            for candidate in [dir.join(format!("{program}.exe")), dir.join(program)] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        PathBuf::from(program)
    }
}

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<CmdOutput, ToolError> {
        self.run_env(program, args, cwd, &[])
    }

    fn run_env(&self, program: &str, args: &[String], cwd: Option<&Path>, env: &[(&str, &str)]) -> Result<CmdOutput, ToolError> {
        let mut cmd = Command::new(self.resolve(program));
        cmd.args(args);
        cmd.envs(env.iter().copied());
        no_console_window(&mut cmd);
        if let Some(dir) = cwd {
            if !dir.is_dir() {
                return Err(ToolError::Io(format!("folder does not exist: {}", dir.display())));
            }
            cmd.current_dir(dir);
        }
        let out = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ToolError::ToolMissing(program.to_string()),
            _ => ToolError::Io(e.to_string()),
        })?;
        Ok(CmdOutput {
            status: out.status.code().unwrap_or(-1),
            stdout: normalize(&out.stdout),
            stderr: normalize(&out.stderr),
        })
    }
}

struct Expectation {
    program: String,
    args_prefix: Vec<String>,
    output: CmdOutput,
}

/// Test double: replays scripted outputs in FIFO order per program and records every call.
#[derive(Default)]
pub struct FakeRunner {
    expected: Mutex<VecDeque<Expectation>>,
    calls: Mutex<Vec<(String, Vec<String>)>>,
    envs: Mutex<Vec<Vec<(String, String)>>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn expect(&self, program: &str, args_prefix: &[&str], output: CmdOutput) {
        self.expected.lock().unwrap().push_back(Expectation {
            program: program.to_string(),
            args_prefix: args_prefix.iter().map(|s| s.to_string()).collect(),
            output,
        });
    }

    pub fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
    }

    /// The extra environment of each call, in call order (empty for plain `run`).
    pub fn envs(&self) -> Vec<Vec<(String, String)>> {
        self.envs.lock().unwrap().clone()
    }
}

impl CommandRunner for FakeRunner {
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>) -> Result<CmdOutput, ToolError> {
        self.run_env(program, args, cwd, &[])
    }

    fn run_env(&self, program: &str, args: &[String], _cwd: Option<&Path>, env: &[(&str, &str)]) -> Result<CmdOutput, ToolError> {
        self.envs.lock().unwrap().push(env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        self.calls.lock().unwrap().push((program.to_string(), args.to_vec()));
        let mut expected = self.expected.lock().unwrap();
        let pos = expected
            .iter()
            .position(|e| e.program == program && args.starts_with(&e.args_prefix));
        match pos {
            Some(i) => Ok(expected.remove(i).unwrap().output),
            None => Err(ToolError::ToolMissing(program.to_string())),
        }
    }
}
