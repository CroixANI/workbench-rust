//! Workbench as a local web app.
//!
//! The binary serves the UI on 127.0.0.1 and hands everything else to the core.
//! Nothing listens on the network, and every API call needs the random token
//! printed at startup (it is part of the URL that gets opened).
//!
//! Settings (environment variables):
//!   WORKBENCH_HOME          data folder (default: ~/.workbench)
//!   WORKBENCH_PORT          preferred port (default: 4317)
//!   WORKBENCH_NO_OPEN       do not open a browser
//!   WORKBENCH_UI_DIR        serve UI files from this folder instead of the built-in copy
//!   WORKBENCH_CLAUDE_BIN    full path to the Claude Code CLI
//!   WORKBENCH_COPILOT_BIN   full path to the Copilot CLI
//!   WORKBENCH_AZ_BIN        full path to the Azure CLI (`az`), used for Azure DevOps work items

mod api;
mod assets;
mod http;

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use workbench_core::{providers, util, Hub};

const DEFAULT_PORT: u16 = 4317;

pub struct Config {
    pub token: String,
    /// Host header values we answer to.
    pub hosts: [String; 2],
    pub default_cwd: String,
}

fn main() {
    let home = std::env::var_os("WORKBENCH_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let user_home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            Some(PathBuf::from(user_home).join(".workbench"))
        })
        .unwrap_or_else(|| PathBuf::from(".workbench"));
    let hub = Hub::open(home.clone(), providers::all()).unwrap_or_else(|e| {
        eprintln!("workbench: cannot open data folder {}: {e}", home.display());
        std::process::exit(1);
    });

    let wanted = std::env::var("WORKBENCH_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let listener = TcpListener::bind(("127.0.0.1", wanted))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .unwrap_or_else(|e| {
            eprintln!("workbench: cannot listen on 127.0.0.1: {e}");
            std::process::exit(1);
        });
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(wanted);

    let config = Arc::new(Config {
        token: util::random_hex(2),
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        default_cwd: std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    });
    let url = format!("http://127.0.0.1:{port}/?token={}", config.token);
    println!("Workbench is running.\n  Open:  {url}\n  Data:  {}\n  Stop:  Ctrl+C", home.display());
    if std::env::var_os("WORKBENCH_NO_OPEN").is_none() {
        open_browser(&url);
    }

    for stream in listener.incoming().flatten() {
        let (hub, config) = (hub.clone(), config.clone());
        thread::spawn(move || {
            let _ = api::handle(&hub, &config, stream);
        });
    }
}

fn open_browser(url: &str) {
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        Command::new("cmd").args(["/C", "start", "", url]).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
    if result.is_err() {
        println!("  (could not open a browser; copy the link above)");
    }
}
