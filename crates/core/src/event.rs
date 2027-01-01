//! The provider-neutral vocabulary of a conversation.
//!
//! Every backend translates its own protocol into these events, and every UI
//! renders only these. Adding a capability (say, context usage) means adding a
//! variant here, emitting it from a provider, and rendering it in the UI.

use serde_json::{json, Map, Value};

/// One button the user can press to answer a `Request`.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once`, `reject_always` (ACP naming).
    pub kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RequestKind {
    /// "May I run this tool?"
    Permission,
    /// A form of structured questions; `input.questions` describes the fields.
    Questions,
}

/// Something the agent cannot continue without: the turn waits for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub request_id: String,
    pub kind: RequestKind,
    pub tool: String,
    pub input: Value,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    // Saved to the transcript.
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        text: String,
        is_error: bool,
    },
    Error {
        text: String,
    },
    /// What one finished turn consumed. For subscription logins the cost is
    /// the list-price estimate the CLI reports, not money actually charged.
    Usage {
        cost_usd: f64,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_write_tokens: u64,
        duration_ms: u64,
        model: String,
    },
    // Live only.
    /// A streamed piece of the assistant message being written.
    Delta {
        text: String,
    },
    Info {
        model: String,
        auth: String,
    },
    Status {
        running: bool,
    },
    Request(Request),
    RequestDone {
        request_id: String,
    },
    /// A session was created or its metadata changed.
    Session {
        meta: Value,
    },
    /// A project was created.
    Project {
        project: Value,
    },
    /// A task was created or changed.
    Task {
        task: Value,
    },
}

impl Event {
    pub fn kind(&self) -> &'static str {
        match self {
            Event::User { .. } => "user",
            Event::Assistant { .. } => "assistant",
            Event::Tool { .. } => "tool",
            Event::ToolResult { .. } => "tool_result",
            Event::Error { .. } => "error",
            Event::Usage { .. } => "usage",
            Event::Delta { .. } => "delta",
            Event::Info { .. } => "info",
            Event::Status { .. } => "status",
            Event::Request(_) => "request",
            Event::RequestDone { .. } => "request_done",
            Event::Session { .. } => "session",
            Event::Project { .. } => "project",
            Event::Task { .. } => "task",
        }
    }

    /// Whether the event belongs in the transcript on disk. Saved events also
    /// get a `seq` number from the hub: their position in the transcript.
    pub fn is_saved(&self) -> bool {
        matches!(
            self,
            Event::User { .. }
                | Event::Assistant { .. }
                | Event::Tool { .. }
                | Event::ToolResult { .. }
                | Event::Error { .. }
                | Event::Usage { .. }
        )
    }

    /// The wire and on-disk form: a flat JSON object with `type`, `session`, `ts`.
    pub fn to_json(&self, session: &str, ts: u64) -> Value {
        let body = match self {
            Event::User { text } | Event::Assistant { text } | Event::Error { text } | Event::Delta { text } => {
                json!({ "text": text })
            }
            Event::Tool { id, name, input } => json!({ "id": id, "name": name, "input": input }),
            Event::ToolResult { id, text, is_error } => json!({ "id": id, "text": text, "is_error": is_error }),
            Event::Info { model, auth } => json!({ "model": model, "auth": auth }),
            Event::Status { running } => json!({ "running": running }),
            Event::Request(r) => json!({
                "request_id": r.request_id,
                "kind": match r.kind { RequestKind::Permission => "permission", RequestKind::Questions => "questions" },
                "tool": r.tool,
                "input": r.input,
                "options": r.choices.iter().map(|c| json!({ "id": c.id, "name": c.name, "kind": c.kind })).collect::<Vec<_>>(),
            }),
            Event::RequestDone { request_id } => json!({ "request_id": request_id }),
            Event::Session { meta } => json!({ "meta": meta }),
            Event::Project { project } => json!({ "project": project }),
            Event::Task { task } => json!({ "task": task }),
            Event::Usage {
                cost_usd,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_write_tokens,
                duration_ms,
                model,
            } => json!({
                "cost_usd": cost_usd, "input_tokens": input_tokens, "output_tokens": output_tokens,
                "cache_read_tokens": cache_read_tokens, "cache_write_tokens": cache_write_tokens,
                "duration_ms": duration_ms, "model": model,
            }),
        };
        let mut object = match body {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        object.insert("type".into(), json!(self.kind()));
        object.insert("session".into(), json!(session));
        object.insert("ts".into(), json!(ts));
        Value::Object(object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_form_is_flat_and_tagged() {
        let event = Event::ToolResult { id: "t1".into(), text: "done".into(), is_error: false };
        assert_eq!(
            event.to_json("s1", 7),
            json!({ "type": "tool_result", "session": "s1", "ts": 7, "id": "t1", "text": "done", "is_error": false })
        );
    }

    #[test]
    fn only_conversation_content_is_saved() {
        assert!(Event::User { text: "hi".into() }.is_saved());
        assert!(!Event::Delta { text: "h".into() }.is_saved());
        assert!(!Event::Status { running: true }.is_saved());
    }
}
