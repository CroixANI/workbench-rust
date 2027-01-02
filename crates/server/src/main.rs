//! Workbench as a desktop program.
//!
//! The binary serves the UI on 127.0.0.1, shows it in its own window (or in a
//! browser tab) and hands everything else to the core.
//! Nothing listens on the network, and every API call needs the random token
//! printed at startup (it is part of the URL that gets opened).
//!
//! Settings (environment variables):
//!   WORKBENCH_HOME          data folder (default: ~/.workbench)
//!   WORKBENCH_PORT          preferred port (default: 4317)
//!   WORKBENCH_NO_OPEN       open neither a window nor a browser
//!   WORKBENCH_WINDOW        1: own window, 0: a browser tab (default: window on Windows, tab elsewhere)
//!   WORKBENCH_UI_DIR        serve UI files from this folder instead of the built-in copy
//!   WORKBENCH_CLAUDE_BIN    full path to the Claude Code CLI
//!   WORKBENCH_COPILOT_BIN   full path to the Copilot CLI
//!   WORKBENCH_AZ_BIN        full path to the Azure CLI (`az`), used for Azure DevOps work items

#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod assets;
mod http;
#[cfg(any(windows, target_os = "macos"))]
mod window;

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use workbench_core::{process, providers, util, Hub};

const DEFAULT_PORT: u16 = 4317;

pub struct Config {
    pub token: String,
    /// Host header values we answer to.
    pub hosts: [String; 2],
    pub default_cwd: String,
}

/// How the interface is shown.
#[derive(PartialEq)]
enum Show {
    Window,
    Browser,
    Nothing,
}

fn main() {
    attach_to_parent_console();
    let home = data_folder();
    let hub = Hub::open(home.clone(), providers::all()).unwrap_or_else(|e| {
        eprintln!("workbench: cannot open data folder {}: {e}", home.display());
        std::process::exit(1);
    });
    let listener = listen();
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(DEFAULT_PORT);
    let config = Arc::new(Config {
        token: util::random_hex(2),
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        default_cwd: std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    });
    let url = format!("http://127.0.0.1:{port}/?token={}", config.token);
    println!("Workbench is running.\n  Open:  {url}\n  Data:  {}\n  Stop:  Ctrl+C", home.display());

    let server = thread::spawn(move || serve(listener, hub, config));
    match how_to_show() {
        Show::Window => show_window(&url, &home),
        Show::Browser => open_outside(&url),
        Show::Nothing => {}
    }
    let _ = server.join();
}

fn data_folder() -> PathBuf {
    std::env::var_os("WORKBENCH_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let user_home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Some(PathBuf::from(user_home).join(".workbench"))
        })
        .unwrap_or_else(|| PathBuf::from(".workbench"))
}

/// The preferred port, or any free one when it is taken.
fn listen() -> TcpListener {
    let wanted = std::env::var("WORKBENCH_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    TcpListener::bind(("127.0.0.1", wanted)).or_else(|_| TcpListener::bind(("127.0.0.1", 0))).unwrap_or_else(|e| {
        eprintln!("workbench: cannot listen on 127.0.0.1: {e}");
        std::process::exit(1);
    })
}

fn serve(listener: TcpListener, hub: Arc<Hub>, config: Arc<Config>) {
    for stream in listener.incoming().flatten() {
        let (hub, config) = (hub.clone(), config.clone());
        thread::spawn(move || {
            let _ = api::handle(&hub, &config, stream);
        });
    }
}

fn how_to_show() -> Show {
    if std::env::var_os("WORKBENCH_NO_OPEN").is_some() {
        return Show::Nothing;
    }
    let asked = std::env::var("WORKBENCH_WINDOW").ok();
    let window = match asked.as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => cfg!(windows),
    };
    if window && cfg!(any(windows, target_os = "macos")) {
        Show::Window
    } else {
        Show::Browser
    }
}

/// Runs until the window is closed, which ends the program. When the window
/// cannot be made (no web view on this computer), a browser tab is used instead.
#[cfg(any(windows, target_os = "macos"))]
fn show_window(url: &str, home: &Path) {
    if let Err(e) = window::run(url, home) {
        eprintln!("workbench: cannot open a window ({e}); using the browser instead");
        open_outside(url);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn show_window(url: &str, _home: &Path) {
    open_outside(url);
}

/// Hand an address or a folder to the system: a browser for the first, the file manager for the second.
pub fn open_outside(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut start = Command::new("cmd");
        start.args(["/C", "start", ""]);
        start
    } else {
        Command::new("xdg-open")
    };
    process::hide_console(&mut command);
    if command.arg(url).spawn().is_err() {
        println!("  (could not open a browser; copy the link above)");
    }
}

/// On Windows the program has no console of its own, so that a double click
/// shows only the window. Started from a terminal, it prints there.
#[cfg(windows)]
fn attach_to_parent_console() {
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_to_parent_console() {}
