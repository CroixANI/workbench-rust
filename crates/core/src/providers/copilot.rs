//! GitHub Copilot CLI, driven through its Agent Client Protocol server:
//!
//!   copilot --acp --stdio
//!
//! ACP is JSON-RPC 2.0 as newline-delimited JSON. The handshake is
//! `initialize` -> `session/new` (or `session/load` to continue an old one),
//! then one `session/prompt` per turn. The agent streams `session/update`
//! notifications and asks for approvals with `session/request_permission`.
//!
//! NOTE: written against the published protocol and not yet run against a
//! real `copilot` binary (ACP in Copilot CLI is in public preview).

use crate::event::{Choice, Event, Request, RequestKind};
use crate::process::{JsonProcess, Launch, Writer};
use crate::provider::{Answer, Provider, ProviderSpec, Sink};
use crate::util::clip;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const ID_INITIALIZE: u64 = 1;
const ID_SESSION: u64 = 2;
const FIRST_PROMPT_ID: u64 = 100;
const MAX_TOOL_TEXT: usize = 20_000;

#[derive(Default)]
struct Shared {
    acp_session: Option<String>,
    /// Prompts typed before the handshake finished.
    queued: Vec<String>,
    next_id: u64,
    /// Our request id -> (JSON-RPC id, option ids offered by the agent).
    pending: HashMap<String, (Value, Vec<String>)>,
    /// Text of the assistant message being streamed.
    text: String,
    /// True while `session/load` replays old history, which we already have.
    replaying: bool,
}

pub fn spec() -> ProviderSpec {
    ProviderSpec {
        name: "copilot",
        options: Vec::new(),
        build: Box::new(|sink| {
            let shared = Arc::new(Mutex::new(Shared { next_id: FIRST_PROMPT_ID, ..Shared::default() }));
            Box::new(Copilot { link: Link { sink, shared }, process: None })
        }),
    }
}

struct Copilot {
    link: Link,
    process: Option<JsonProcess>,
}

impl Copilot {
    fn process(&mut self) -> Result<&JsonProcess, String> {
        if !self.process.as_ref().is_some_and(JsonProcess::is_alive) {
            self.process = Some(self.spawn()?);
        }
        Ok(self.process.as_ref().unwrap())
    }

    fn spawn(&self) -> Result<JsonProcess, String> {
        *self.link.shared.lock().unwrap() = Shared { next_id: FIRST_PROMPT_ID, ..Shared::default() };
        let cwd = self.link.sink.cwd();
        let launch = Launch {
            env_key: "WORKBENCH_COPILOT_BIN",
            name: "copilot",
            args: vec!["--acp".into(), "--stdio".into()],
            cwd: &cwd,
        };
        let (reader, closer) = (self.link.clone(), self.link.clone());
        let handshake_cwd = cwd.clone();
        let process = JsonProcess::spawn(
            launch,
            move |writer, message| reader.on_message(writer, &handshake_cwd, &message),
            move |stderr| closer.on_exit(stderr),
        )?;
        process.write(&json!({
            "jsonrpc": "2.0", "id": ID_INITIALIZE, "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "workbench", "version": env!("CARGO_PKG_VERSION") },
            },
        }))?;
        Ok(process)
    }
}

impl Provider for Copilot {
    fn send(&mut self, text: &str) -> Result<(), String> {
        let shared = self.link.shared.clone();
        let process = self.process()?;
        let mut shared = shared.lock().unwrap();
        if shared.acp_session.is_none() {
            shared.queued.push(text.to_string());
            return Ok(());
        }
        let message = prompt_message(&mut shared, text);
        process.write(&message)
    }

    fn respond(&mut self, request_id: &str, answer: &Answer) -> Result<(), String> {
        let waiting = self.link.shared.lock().unwrap().pending.remove(request_id);
        let (rpc_id, offered) = waiting.ok_or("this request is no longer waiting")?;
        let outcome = if offered.contains(&answer.choice) {
            json!({ "outcome": "selected", "optionId": answer.choice })
        } else {
            json!({ "outcome": "cancelled" })
        };
        self.process()?.write(&json!({ "jsonrpc": "2.0", "id": rpc_id, "result": { "outcome": outcome } }))?;
        self.link.sink.emit(Event::RequestDone { request_id: request_id.to_string() });
        Ok(())
    }

    fn interrupt(&mut self) -> Result<(), String> {
        let session = self.link.shared.lock().unwrap().acp_session.clone();
        match (self.process.as_ref().filter(|p| p.is_alive()), session) {
            (Some(process), Some(id)) => {
                process.write(&json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": id } }))
            }
            _ => Ok(()),
        }
    }
}

fn prompt_message(shared: &mut Shared, text: &str) -> Value {
    shared.next_id += 1;
    json!({
        "jsonrpc": "2.0", "id": shared.next_id, "method": "session/prompt",
        "params": { "sessionId": shared.acp_session, "prompt": [{ "type": "text", "text": text }] },
    })
}

/// The reading side: what the agent says, turned into neutral events.
#[derive(Clone)]
struct Link {
    sink: Sink,
    shared: Arc<Mutex<Shared>>,
}

impl Link {
    fn fail(&self, text: String) {
        self.sink.emit(Event::Error { text });
        self.sink.emit(Event::Status { running: false });
    }

    /// Turn the streamed chunks collected so far into one saved message.
    fn flush_text(&self) {
        let text = std::mem::take(&mut self.shared.lock().unwrap().text);
        if !text.trim().is_empty() {
            self.sink.emit(Event::Assistant { text });
        }
    }

    fn on_exit(&self, stderr: Option<String>) {
        if let Some(text) = stderr {
            self.sink.emit(Event::Error { text });
        }
        self.flush_text();
        let waiting: Vec<String> = self.shared.lock().unwrap().pending.drain().map(|(id, _)| id).collect();
        for request_id in waiting {
            self.sink.emit(Event::RequestDone { request_id });
        }
        self.sink.emit(Event::Status { running: false });
    }

    fn on_message(&self, writer: &Writer, cwd: &str, m: &Value) {
        match (m["method"].is_string(), !m["id"].is_null()) {
            (true, true) => self.on_request(writer, m),
            (true, false) => self.on_notification(m),
            (false, true) => self.on_response(writer, cwd, m),
            _ => {}
        }
    }

    fn on_response(&self, writer: &Writer, cwd: &str, m: &Value) {
        let error = (!m["error"].is_null()).then(|| {
            let text = m["error"]["message"].as_str().unwrap_or("unknown error");
            format!("Copilot CLI: {text}. If you are not signed in, run `copilot` in a terminal and use /login.")
        });
        match m["id"].as_u64().unwrap_or(0) {
            ID_INITIALIZE => self.open_session(writer, cwd, m, error),
            ID_SESSION => self.session_opened(writer, m, error),
            _ => self.turn_ended(error),
        }
    }

    /// After `initialize`: continue the earlier conversation if the CLI can load it, else start one.
    fn open_session(&self, writer: &Writer, cwd: &str, m: &Value, error: Option<String>) {
        if let Some(e) = error {
            return self.fail(e);
        }
        let can_load = m["result"]["agentCapabilities"]["loadSession"] == true;
        let request = match self.sink.resume_id() {
            Some(old) if can_load => {
                self.shared.lock().unwrap().replaying = true;
                json!({ "jsonrpc": "2.0", "id": ID_SESSION, "method": "session/load",
                        "params": { "sessionId": old, "cwd": cwd, "mcpServers": [] } })
            }
            _ => json!({ "jsonrpc": "2.0", "id": ID_SESSION, "method": "session/new",
                         "params": { "cwd": cwd, "mcpServers": [] } }),
        };
        if let Err(e) = writer.write(&request) {
            self.fail(e);
        }
    }

    /// The session exists: remember its id and send the prompts that were waiting for it.
    fn session_opened(&self, writer: &Writer, m: &Value, error: Option<String>) {
        if let Some(e) = error {
            return self.fail(e);
        }
        let loaded = self.shared.lock().unwrap().replaying;
        let acp_session = match m["result"]["sessionId"].as_str() {
            Some(id) => Some(id.to_string()),
            None if loaded => self.sink.resume_id(),
            None => None,
        };
        let Some(acp_session) = acp_session else {
            return self.fail("Copilot CLI did not return a session id".into());
        };
        self.sink.set_resume_id(&acp_session);
        let prompts: Vec<Value> = {
            let mut shared = self.shared.lock().unwrap();
            shared.replaying = false;
            shared.text.clear();
            shared.acp_session = Some(acp_session);
            let queued = std::mem::take(&mut shared.queued);
            queued.iter().map(|text| prompt_message(&mut shared, text)).collect()
        };
        for prompt in prompts {
            if let Err(e) = writer.write(&prompt) {
                return self.fail(e);
            }
        }
    }

    /// The answer to `session/prompt`: the turn is over.
    fn turn_ended(&self, error: Option<String>) {
        self.flush_text();
        if let Some(text) = error {
            self.sink.emit(Event::Error { text });
        }
        self.sink.emit(Event::Status { running: false });
    }

    fn on_notification(&self, m: &Value) {
        if m["method"] != "session/update" || self.shared.lock().unwrap().replaying {
            return;
        }
        let update = &m["params"]["update"];
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        match update["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => {
                if let Some(chunk) = update["content"]["text"].as_str() {
                    self.shared.lock().unwrap().text.push_str(chunk);
                    self.sink.emit(Event::Delta { text: chunk.to_string() });
                }
            }
            "tool_call" => {
                self.flush_text();
                let name = update["title"].as_str().or(update["kind"].as_str()).unwrap_or("tool");
                self.sink.emit(Event::Tool {
                    id: text(&update["toolCallId"]),
                    name: name.to_string(),
                    input: update["rawInput"].clone(),
                });
            }
            "tool_call_update" => {
                let status = update["status"].as_str().unwrap_or("");
                if status == "completed" || status == "failed" {
                    self.sink.emit(Event::ToolResult {
                        id: text(&update["toolCallId"]),
                        text: clip(&tool_output(update), MAX_TOOL_TEXT),
                        is_error: status == "failed",
                    });
                }
            }
            _ => {}
        }
    }

    fn on_request(&self, writer: &Writer, m: &Value) {
        if m["method"] != "session/request_permission" {
            let _ = writer.write(&json!({
                "jsonrpc": "2.0", "id": m["id"],
                "error": { "code": -32601, "message": "Method not supported by this client" },
            }));
            return;
        }
        let params = &m["params"];
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let choices: Vec<Choice> = params["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| Choice { id: text(&o["optionId"]), name: text(&o["name"]), kind: text(&o["kind"]) })
            .collect();
        let request_id = format!("acp-{}", m["id"]);
        let offered = choices.iter().map(|c| c.id.clone()).collect();
        self.shared.lock().unwrap().pending.insert(request_id.clone(), (m["id"].clone(), offered));
        self.sink.emit(Event::Request(Request {
            request_id,
            kind: RequestKind::Permission,
            tool: params["toolCall"]["title"].as_str().unwrap_or("tool").to_string(),
            input: params["toolCall"]["rawInput"].clone(),
            choices,
        }));
    }
}

fn tool_output(update: &Value) -> String {
    let parts: Vec<String> = update["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["content"]["text"].as_str().or(c["text"].as_str()).map(String::from))
        .collect();
    if !parts.is_empty() {
        return parts.join("\n");
    }
    match &update["rawOutput"] {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
