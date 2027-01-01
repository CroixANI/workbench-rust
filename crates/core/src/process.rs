//! A child CLI that speaks newline-delimited JSON on stdin and stdout.
//!
//! Both Claude Code and Copilot CLI work this way, and so will most agent CLIs,
//! so spawning, reading, error capture and shutdown live here once.

use crate::util::clip;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

pub struct Launch<'a> {
    /// Environment variable that overrides the binary path. Needed on Windows,
    /// where an npm install gives `name.cmd` in a place that may not be on PATH.
    pub env_key: &'a str,
    pub name: &'a str,
    pub args: Vec<String>,
    pub cwd: &'a str,
}

/// Writes JSON lines to the child. Cheap to clone and safe to share.
#[derive(Clone)]
pub struct Writer(Arc<Mutex<Option<ChildStdin>>>);

impl Writer {
    pub fn write(&self, message: &Value) -> Result<(), String> {
        let mut guard = self.0.lock().unwrap();
        let stdin = guard.as_mut().ok_or("the assistant process was closed")?;
        writeln!(stdin, "{message}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("the assistant process is not accepting input: {e}"))
    }
}

pub struct JsonProcess {
    writer: Writer,
    alive: Arc<AtomicBool>,
}

impl JsonProcess {
    /// Start the CLI. `on_line` gets every JSON line it prints, on a background
    /// thread. `on_exit` runs once when it ends, with its error output if it failed.
    pub fn spawn(
        launch: Launch,
        mut on_line: impl FnMut(&Writer, Value) + Send + 'static,
        on_exit: impl FnOnce(Option<String>) + Send + 'static,
    ) -> Result<JsonProcess, String> {
        let mut child = start(&launch).map_err(|e| e.to_string())?;
        let writer = Writer(Arc::new(Mutex::new(Some(child.stdin.take().ok_or("no stdin")?))));
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let mut stderr = child.stderr.take().ok_or("no stderr")?;
        let alive = Arc::new(AtomicBool::new(true));

        let errors = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        let (reader_writer, reader_alive) = (writer.clone(), alive.clone());
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(message) = serde_json::from_str::<Value>(&line) {
                    on_line(&reader_writer, message);
                }
            }
            reader_alive.store(false, Ordering::SeqCst);
            let failed = !child.wait().is_ok_and(|status| status.success());
            let stderr = errors.join().unwrap_or_default();
            let stderr = stderr.trim();
            on_exit((failed && !stderr.is_empty()).then(|| clip(stderr, 4000)));
        });
        Ok(JsonProcess { writer, alive })
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn write(&self, message: &Value) -> Result<(), String> {
        self.writer.write(message)
    }

    /// End the process politely: closing its input makes the CLI finish and exit.
    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
        self.writer.0.lock().unwrap().take();
    }
}

/// Run a CLI to the end and return what it printed. For tools that answer one
/// question and exit (`az boards query ...`). On failure the error is the
/// tool's own error output. Its input is closed at once, so a tool that asks
/// a question fails instead of waiting.
pub fn run_once(env_key: &str, name: &str, args: &[String]) -> Result<String, String> {
    let launch = Launch { env_key, name, args: args.to_vec(), cwd: "." };
    let mut child = start(&launch).map_err(|e| e.to_string())?;
    drop(child.stdin.take());
    let output = child.wait_with_output().map_err(|e| format!("`{name}` stopped unexpectedly: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    let errors = errors.trim();
    Err(if errors.is_empty() { format!("`{name}` failed ({})", output.status) } else { clip(errors, 2000) })
}

/// The child with piped input and output. It must not inherit the variables
/// that are set when Workbench itself is started from inside Claude Code.
fn command(bin: &str, launch: &Launch) -> Command {
    let mut command = Command::new(bin);
    command
        .args(&launch.args)
        .current_dir(launch.cwd)
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    command
}

/// On Windows a console program started by a program without a console gets a
/// console window of its own. Ours are spoken to through pipes, so none is wanted.
#[cfg(windows)]
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console(_command: &mut Command) {}

fn start(launch: &Launch) -> io::Result<Child> {
    let mut candidates = Vec::new();
    match std::env::var(launch.env_key) {
        Ok(path) if !path.is_empty() => candidates.push(path),
        _ => {
            candidates.push(launch.name.to_string());
            if cfg!(windows) {
                candidates.push(format!("{}.cmd", launch.name));
            }
        }
    }
    let mut last = io::Error::new(io::ErrorKind::NotFound, "nothing to start");
    for bin in candidates {
        match command(&bin, launch).spawn() {
            Ok(child) => return Ok(child),
            Err(e) => {
                let hint = format!("cannot start `{bin}`: {e} (set {} to its full path)", launch.env_key);
                last = io::Error::new(e.kind(), hint);
            }
        }
    }
    Err(last)
}
