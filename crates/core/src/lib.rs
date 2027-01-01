//! Workbench core: everything except the window.
//!
//! Layers, from the bottom up:
//!   - `event`     the provider-neutral vocabulary of a conversation
//!   - `project`   a folder on disk that sessions work in
//!   - `task`      a piece of work being prepared; owns its folder and discussions
//!   - `session`   one discussion: a conversation with one assistant about a task
//!   - `stages`    the kinds of work on a task, each with an editable prompt file
//!   - `store`     where projects, sessions and transcripts live on disk
//!   - `process`   a child CLI that talks JSON lines
//!   - `provider`  the contract one AI backend fulfils
//!   - `providers` the backends themselves (Claude Code, Copilot CLI)
//!   - `azure`     Azure DevOps work items, read through the `az` CLI
//!   - `config`    `config.json`, the settings file the user may edit by hand
//!   - `hub`       ties it together and fans events out to the UIs
//!
//! A shell (the local web server today, a desktop window later) only needs `Hub`.
//! A new AI backend is one file in `providers` plus one line in `providers::all`.
//! A new kind of conversation content is one variant in `event`.

pub mod azure;
pub mod config;
pub mod event;
pub mod hub;
pub mod process;
pub mod project;
pub mod provider;
pub mod providers;
pub mod session;
pub mod stages;
pub mod store;
pub mod task;
pub mod util;

pub use azure::{AzureConfig, WorkItem};
pub use event::{Choice, Event, Request, RequestKind};
pub use hub::{History, Hub, SessionSummary};
pub use project::Project;
pub use provider::{Answer, OptionChoice, OptionSpec, Provider, ProviderSpec, Sink};
pub use session::SessionMeta;
pub use task::Task;
