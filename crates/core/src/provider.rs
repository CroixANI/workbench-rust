//! The contract one AI backend fulfils.
//!
//! A provider owns the child process of an official CLI for one session. It
//! never touches that CLI's credentials: login stays inside the unmodified
//! binary, and the provider only exchanges JSON lines with it.

use crate::event::Event;
use crate::hub::Hub;
use serde_json::{json, Value};
use std::sync::Arc;

/// The user's reply to a `Request` event.
pub struct Answer {
    /// `id` of the `Choice` that was pressed.
    pub choice: String,
    /// For question forms: `{question text: answer}`.
    pub answers: Option<Value>,
    /// Optional explanation when declining.
    pub message: Option<String>,
}

pub trait Provider: Send {
    /// Start a new turn with the user's text.
    fn send(&mut self, text: &str) -> Result<(), String>;
    /// Answer a pending request.
    fn respond(&mut self, request_id: &str, answer: &Answer) -> Result<(), String>;
    /// Stop the current turn.
    fn interrupt(&mut self) -> Result<(), String>;
    /// The session's settings changed (only called between turns). Providers
    /// that read settings when they start their CLI restart it here.
    fn reconfigure(&mut self) {}
}

/// One value a session option can take.
pub struct OptionChoice {
    /// What is stored in the session's settings; `""` means "the CLI's default".
    pub value: &'static str,
    pub label: &'static str,
}

/// A per-session setting a backend offers, such as the model or the effort.
/// The UI draws these generically, so a new option needs no UI code.
pub struct OptionSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub choices: Vec<OptionChoice>,
}

/// Everything the hub knows about a backend.
pub struct ProviderSpec {
    pub name: &'static str,
    pub options: Vec<OptionSpec>,
    /// Builds the provider for one session.
    pub build: Box<dyn Fn(Sink) -> Box<dyn Provider> + Send + Sync>,
}

impl ProviderSpec {
    pub fn to_json(&self) -> Value {
        let options: Vec<Value> = self
            .options
            .iter()
            .map(|o| {
                let choices: Vec<Value> =
                    o.choices.iter().map(|c| json!({ "value": c.value, "label": c.label })).collect();
                json!({ "id": o.id, "label": o.label, "choices": choices })
            })
            .collect();
        json!({ "name": self.name, "options": options })
    }
}

/// A provider's only way to talk back: scoped to its own chat.
#[derive(Clone)]
pub struct Sink {
    hub: Arc<Hub>,
    chat: String,
}

impl Sink {
    pub(crate) fn new(hub: Arc<Hub>, chat: String) -> Sink {
        Sink { hub, chat }
    }

    pub fn emit(&self, event: Event) {
        self.hub.emit(&self.chat, event);
    }

    pub fn cwd(&self) -> String {
        self.hub.chat(&self.chat).map(|c| c.cwd).unwrap_or_else(|| ".".into())
    }

    /// The chat's own folder, where notes and results about the work are kept.
    /// It is outside the project folder, so the assistant needs to be told.
    pub fn task_folder(&self) -> Option<String> {
        self.hub.chat(&self.chat).map(|_| self.hub.chat_folder(&self.chat).to_string_lossy().into_owned())
    }

    /// The chosen value of one of the provider's options, unless it is the default.
    pub fn setting(&self, option: &str) -> Option<String> {
        let settings = self.hub.chat(&self.chat)?.settings;
        settings[option].as_str().filter(|v| !v.is_empty()).map(String::from)
    }

    /// The backend's own conversation id saved earlier, if any.
    pub fn resume_id(&self) -> Option<String> {
        self.hub.chat(&self.chat).and_then(|c| c.resume_id)
    }

    pub fn set_resume_id(&self, resume_id: &str) {
        self.hub.set_resume_id(&self.chat, resume_id);
    }
}
