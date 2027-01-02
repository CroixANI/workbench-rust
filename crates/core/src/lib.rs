//! Workbench core: everything except the window.
//!
//! Layers, from the bottom up:
//!   - `event`     the provider-neutral vocabulary of a conversation
//!   - `project`   a folder on disk that chats work in
//!   - `chat`      a chat is the task: a conversation with a number and a folder
//!   - `mentions`  work items named in a message
//!   - `stages`    the kinds of work on a task, each with an editable prompt file
//!   - `store`     where projects, chats and transcripts live on disk
//!   - `process`   a child CLI that talks JSON lines
//!   - `provider`  the contract one AI backend fulfils
//!   - `providers` the backends themselves (Claude Code, Copilot CLI)
//!   - `azure`     Azure DevOps work items, read through the `az` CLI
//!   - `config`    `config.json`, the settings file the user may edit by hand
//!   - `hub`       ties it together and fans events out to the UIs
//!
//! A shell (the local web server with its window) only needs `Hub`.
//! A new AI backend is one file in `providers` plus one line in `providers::all`.
//! A new kind of conversation content is one variant in `event`.

pub mod azure;
pub mod chat;
pub mod config;
pub mod event;
pub mod hub;
pub mod mentions;
pub mod process;
pub mod project;
pub mod provider;
pub mod providers;
pub mod stages;
pub mod store;
pub mod util;

pub use azure::{AzureConfig, WorkItem};
pub use chat::{Chat, Item};
pub use event::{Choice, Event, Request, RequestKind};
pub use hub::{ChatSummary, History, Hub, NewChat};
pub use project::Project;
pub use provider::{Answer, OptionChoice, OptionSpec, Provider, ProviderSpec, Sink};
