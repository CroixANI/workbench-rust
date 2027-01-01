//! Claude Code, driven as a child process in its streaming JSON mode:
//!
//!   claude -p --input-format stream-json --output-format stream-json
//!          --verbose --include-partial-messages --permission-prompt-tool stdio
//!
//! One process lives as long as the session is open and handles many turns.
//! After a restart of the app the conversation continues with `--resume <id>`.
//! Tool approvals and `AskUserQuestion` arrive as `control_request` lines and
//! are answered with `control_response` lines.
//!
//! Model and effort are start-up flags, so changing them between turns closes
//! the process; the next turn starts a new one that resumes the conversation.

use crate::event::{Choice, Event, Request, RequestKind};
use crate::process::{JsonProcess, Launch};
use crate::provider::{Answer, OptionChoice, OptionSpec, Provider, ProviderSpec, Sink};
use crate::util::clip;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const MAX_TOOL_TEXT: usize = 20_000;

/// request_id -> the tool input of a `can_use_tool` request, kept until answered.
type Pending = Arc<Mutex<HashMap<String, Value>>>;

/// Option id -> the CLI flag that carries it.
const FLAGS: [(&str, &str); 2] = [("model", "--model"), ("effort", "--effort")];

/// Value and label. Aliases, so each always means the latest model of that family.
const MODELS: &[(&str, &str)] =
    &[("", "Default model"), ("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

const EFFORTS: &[(&str, &str)] = &[
    ("", "Default effort"),
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];

/// The fixed part of the command line: streaming JSON both ways, approvals over stdio.
const BASE_ARGS: [&str; 9] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--permission-prompt-tool",
    "stdio",
];

pub fn spec() -> ProviderSpec {
    let choices = |values: &[(&'static str, &'static str)]| {
        values.iter().map(|&(value, label)| OptionChoice { value, label }).collect::<Vec<_>>()
    };
    ProviderSpec {
        name: "claude",
        options: vec![
            OptionSpec { id: "model", label: "Model", choices: choices(MODELS) },
            OptionSpec { id: "effort", label: "Effort", choices: choices(EFFORTS) },
        ],
        build: Box::new(|sink| {
            Box::new(Claude {
                sink,
                process: None,
                pending: Pending::default(),
                stopping: Arc::default(),
                generation: Arc::default(),
                interrupts: 0,
            })
        }),
    }
}

struct Claude {
    sink: Sink,
    process: Option<JsonProcess>,
    pending: Pending,
    /// Set when the user pressed Stop, until the turn reports its end.
    stopping: Arc<AtomicBool>,
    /// Counts the processes started for this session, so that a process closed
    /// on purpose cannot report "turn ended" for its successor.
    generation: Arc<AtomicU64>,
    interrupts: u64,
}

impl Claude {
    fn process(&mut self) -> Result<&JsonProcess, String> {
        if !self.process.as_ref().is_some_and(JsonProcess::is_alive) {
            self.process = Some(self.spawn()?);
        }
        Ok(self.process.as_ref().unwrap())
    }

    /// The command line for this session. The task's notes live outside the
    /// repository, so `--add-dir` makes them part of the workspace.
    fn arguments(&self) -> Vec<String> {
        let mut args: Vec<String> = BASE_ARGS.map(String::from).to_vec();
        if let Some(id) = self.sink.resume_id() {
            args.extend(["--resume".to_string(), id]);
        }
        if let Some(folder) = self.sink.task_folder() {
            args.extend(["--add-dir".to_string(), folder]);
        }
        for (option, flag) in FLAGS {
            if let Some(value) = self.sink.setting(option) {
                args.extend([flag.to_string(), value]);
            }
        }
        args
    }

    fn spawn(&self) -> Result<JsonProcess, String> {
        let cwd = self.sink.cwd();
        let launch = Launch { env_key: "WORKBENCH_CLAUDE_BIN", name: "claude", args: self.arguments(), cwd: &cwd };

        let (sink, pending, stopping) = (self.sink.clone(), self.pending.clone(), self.stopping.clone());
        let (exit_sink, exit_pending) = (self.sink.clone(), self.pending.clone());
        let mut turn = Turn::default();
        let generation = self.generation.clone();
        let mine = generation.fetch_add(1, Ordering::SeqCst) + 1;
        JsonProcess::spawn(
            launch,
            move |_, message| {
                remember(&sink, &pending, &message);
                for event in translate(&message) {
                    let turn_ended = matches!(event, Event::Status { running: false });
                    for event in turn.settle(event, stopping.load(Ordering::SeqCst)) {
                        sink.emit(event);
                    }
                    if turn_ended {
                        stopping.store(false, Ordering::SeqCst);
                    }
                }
            },
            move |stderr| {
                let closed_on_purpose_and_replaced = generation.load(Ordering::SeqCst) != mine;
                if !closed_on_purpose_and_replaced {
                    report_exit(&exit_sink, &exit_pending, stderr);
                }
            },
        )
    }
}

/// The process ended by itself: show why, and close everything it left open.
fn report_exit(sink: &Sink, pending: &Pending, stderr: Option<String>) {
    if let Some(text) = stderr {
        sink.emit(Event::Error { text });
    }
    for (request_id, _) in pending.lock().unwrap().drain() {
        sink.emit(Event::RequestDone { request_id });
    }
    sink.emit(Event::Status { running: false });
}

/// The reply to a `can_use_tool` request. An allowed `AskUserQuestion` carries
/// the answers back inside its input, as `{question text: chosen label}`.
fn permission_reply(mut input: Value, answer: &Answer) -> Value {
    if answer.choice != "allow" {
        return json!({ "behavior": "deny", "message": answer.message.as_deref().unwrap_or("The user declined this.") });
    }
    if let Some(answers) = &answer.answers {
        input["answers"] = answers.clone();
    }
    json!({ "behavior": "allow", "updatedInput": input })
}

impl Provider for Claude {
    fn send(&mut self, text: &str) -> Result<(), String> {
        self.process()?.write(&json!({ "type": "user", "message": { "role": "user", "content": text } }))
    }

    fn respond(&mut self, request_id: &str, answer: &Answer) -> Result<(), String> {
        let input = self.pending.lock().unwrap().remove(request_id).ok_or("this request is no longer waiting")?;
        let response = permission_reply(input, answer);
        self.process()?.write(&json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": request_id, "response": response },
        }))?;
        self.sink.emit(Event::RequestDone { request_id: request_id.to_string() });
        Ok(())
    }

    fn interrupt(&mut self) -> Result<(), String> {
        let Some(process) = self.process.as_ref().filter(|p| p.is_alive()) else { return Ok(()) };
        self.interrupts += 1;
        self.stopping.store(true, Ordering::SeqCst);
        process.write(&json!({
            "type": "control_request",
            "request_id": format!("workbench-interrupt-{}", self.interrupts),
            "request": { "subtype": "interrupt" },
        }))
    }

    /// Close the process so the next turn starts one with the new flags. The
    /// generation moves on first: this exit is not the end of a turn.
    fn reconfigure(&mut self) {
        if let Some(process) = self.process.take() {
            self.generation.fetch_add(1, Ordering::SeqCst);
            process.close();
        }
    }
}

/// The bookkeeping side of a message: what must be kept to continue later.
fn remember(sink: &Sink, pending: &Pending, m: &Value) {
    match m["type"].as_str().unwrap_or("") {
        "system" if m["subtype"] == "init" => {
            if let Some(id) = m["session_id"].as_str() {
                sink.set_resume_id(id);
            }
        }
        "control_request" if m["request"]["subtype"] == "can_use_tool" => {
            if let Some(request_id) = m["request_id"].as_str() {
                pending.lock().unwrap().insert(request_id.to_string(), m["request"]["input"].clone());
            }
        }
        "control_cancel_request" => {
            if let Some(request_id) = m["request_id"].as_str() {
                pending.lock().unwrap().remove(request_id);
            }
        }
        _ => {}
    }
}

/// One line of Claude Code's stream -> the neutral events it stands for.
/// Pure, so the whole protocol mapping is covered by the tests below.
///
/// Messages produced inside a sub-agent carry the id of the tool call that
/// started it; only their tool activity is shown, not their prose.
fn translate(m: &Value) -> Vec<Event> {
    let from_subagent = !m["parent_tool_use_id"].is_null();
    match m["type"].as_str().unwrap_or("") {
        "system" if m["subtype"] == "init" => vec![session_info(m)],
        "stream_event" if !from_subagent => text_delta(&m["event"]).into_iter().collect(),
        "assistant" => blocks(m).filter_map(|block| assistant_block(block, from_subagent)).collect(),
        "user" => blocks(m).filter_map(tool_result).collect(),
        "control_request" if m["request"]["subtype"] == "can_use_tool" && m["request_id"].is_string() => {
            vec![approval_request(m)]
        }
        "control_cancel_request" if m["request_id"].is_string() => {
            vec![Event::RequestDone { request_id: text(&m["request_id"]) }]
        }
        "result" => turn_result(m),
        _ => Vec::new(),
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// The content blocks of an `assistant` or `user` message.
fn blocks(m: &Value) -> impl Iterator<Item = &Value> {
    m["message"]["content"].as_array().into_iter().flatten()
}

fn session_info(m: &Value) -> Event {
    let auth = match m["apiKeySource"].as_str() {
        Some("none") | None => "subscription login".to_string(),
        Some(source) => format!("API key ({source})"),
    };
    Event::Info { model: text(&m["model"]), auth }
}

fn text_delta(event: &Value) -> Option<Event> {
    let delta = &event["delta"];
    let is_text = event["type"] == "content_block_delta" && delta["type"] == "text_delta";
    is_text.then(|| Event::Delta { text: text(&delta["text"]) })
}

fn assistant_block(block: &Value, from_subagent: bool) -> Option<Event> {
    match block["type"].as_str() {
        Some("text") if !from_subagent && !text(&block["text"]).trim().is_empty() => {
            Some(Event::Assistant { text: text(&block["text"]) })
        }
        Some("tool_use") => {
            Some(Event::Tool { id: text(&block["id"]), name: text(&block["name"]), input: block["input"].clone() })
        }
        _ => None,
    }
}

fn tool_result(block: &Value) -> Option<Event> {
    (block["type"] == "tool_result").then(|| Event::ToolResult {
        id: text(&block["tool_use_id"]),
        text: clip(&content_text(&block["content"]), MAX_TOOL_TEXT),
        is_error: block["is_error"] == true,
    })
}

/// A tool wants to run, or `AskUserQuestion` wants answers: both wait for the user.
fn approval_request(m: &Value) -> Event {
    let tool = text(&m["request"]["tool_name"]);
    let kind = if tool == "AskUserQuestion" { RequestKind::Questions } else { RequestKind::Permission };
    let choice = |id: &str, name: &str, kind: &str| Choice { id: id.into(), name: name.into(), kind: kind.into() };
    Event::Request(Request {
        request_id: text(&m["request_id"]),
        kind,
        tool,
        input: m["request"]["input"].clone(),
        choices: vec![choice("allow", "Allow", "allow_once"), choice("deny", "Deny", "reject_once")],
    })
}

/// The end of a turn: its error if it failed, what it used, and "not running".
/// `cost_usd` is the running total of this process; `Turn` turns it into this turn's share.
fn turn_result(m: &Value) -> Vec<Event> {
    let mut events = Vec::new();
    if m["is_error"] == true {
        let reason = m["result"].as_str().or(m["subtype"].as_str()).unwrap_or("the turn failed");
        events.push(Event::Error { text: reason.to_string() });
    }
    let tokens = |key: &str| m["usage"][key].as_u64().unwrap_or(0);
    let models: Vec<&str> =
        m["modelUsage"].as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
    events.push(Event::Usage {
        cost_usd: m["total_cost_usd"].as_f64().unwrap_or(0.0),
        input_tokens: tokens("input_tokens"),
        output_tokens: tokens("output_tokens"),
        cache_read_tokens: tokens("cache_read_input_tokens"),
        cache_write_tokens: tokens("cache_creation_input_tokens"),
        duration_ms: m["duration_ms"].as_u64().unwrap_or(0),
        model: models.join(", "),
    });
    events.push(Event::Status { running: false });
    events
}

/// What has to be remembered across the lines of one process.
#[derive(Default)]
struct Turn {
    /// The assistant text streamed so far in the current message. Claude Code
    /// only reports a message in full once it is complete, so when the user
    /// stops a turn midway the text on screen would otherwise never be saved.
    draft: String,
    /// The process's running cost total at the end of the previous turn.
    billed: f64,
}

impl Turn {
    /// Pass an event through, adjusting how a turn stopped by the user ends:
    /// the half-written message is kept, and the stop is not shown as an error.
    fn settle(&mut self, mut event: Event, stopping: bool) -> Vec<Event> {
        match &event {
            Event::Delta { text } => self.draft.push_str(text),
            Event::Assistant { .. } | Event::Tool { .. } => self.draft.clear(),
            Event::Error { .. } if stopping => {
                let text = std::mem::take(&mut self.draft);
                return if text.trim().is_empty() { vec![] } else { vec![Event::Assistant { text }] };
            }
            Event::Status { running: false } => self.draft.clear(),
            _ => {}
        }
        self.bill(&mut event);
        vec![event]
    }

    /// The CLI reports a running cost total; a turn's cost is the increase.
    fn bill(&mut self, event: &mut Event) {
        if let Event::Usage { cost_usd, .. } = event {
            let total = *cost_usd;
            *cost_usd = (total - self.billed).max(0.0);
            self.billed = total;
        }
    }
}

/// A tool result is either a plain string or a list of content blocks.
fn content_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|b| match b["text"].as_str() {
                Some(text) => text.to_string(),
                None => format!("[{}]", b["type"].as_str().unwrap_or("content")),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shapes below are copied from real Claude Code 2.1 output.

    #[test]
    fn init_reports_subscription_login() {
        let m = json!({ "type": "system", "subtype": "init", "session_id": "abc", "model": "claude-opus-5-6", "apiKeySource": "none" });
        assert_eq!(
            translate(&m),
            vec![Event::Info { model: "claude-opus-5-6".into(), auth: "subscription login".into() }]
        );
    }

    #[test]
    fn streamed_text_becomes_delta() {
        let m = json!({ "type": "stream_event", "parent_tool_use_id": null,
            "event": { "type": "content_block_delta", "delta": { "type": "text_delta", "text": "po" } } });
        assert_eq!(translate(&m), vec![Event::Delta { text: "po".into() }]);
        let thinking = json!({ "type": "stream_event",
            "event": { "type": "content_block_delta", "delta": { "type": "thinking_delta", "thinking": "" } } });
        assert!(translate(&thinking).is_empty());
    }

    #[test]
    fn assistant_blocks_become_text_and_tools() {
        let m = json!({ "type": "assistant", "message": { "content": [
            { "type": "thinking", "thinking": "" },
            { "type": "text", "text": "Running it." },
            { "type": "tool_use", "id": "toolu_1", "name": "Bash", "input": { "command": "ls" } },
        ] } });
        assert_eq!(
            translate(&m),
            vec![
                Event::Assistant { text: "Running it.".into() },
                Event::Tool { id: "toolu_1".into(), name: "Bash".into(), input: json!({ "command": "ls" }) },
            ]
        );
    }

    #[test]
    fn subagent_prose_is_hidden_but_its_tools_are_shown() {
        let m = json!({ "type": "assistant", "parent_tool_use_id": "toolu_0", "message": { "content": [
            { "type": "text", "text": "inner thoughts" },
            { "type": "tool_use", "id": "toolu_2", "name": "Read", "input": {} },
        ] } });
        assert_eq!(translate(&m), vec![Event::Tool { id: "toolu_2".into(), name: "Read".into(), input: json!({}) }]);
    }

    #[test]
    fn tool_results_accept_strings_and_blocks() {
        let m = json!({ "type": "user", "message": { "content": [
            { "type": "tool_result", "tool_use_id": "toolu_1", "content": "User denied this command.", "is_error": true },
            { "type": "tool_result", "tool_use_id": "toolu_2", "content": [{ "type": "text", "text": "a" }, { "type": "image" }] },
        ] } });
        assert_eq!(
            translate(&m),
            vec![
                Event::ToolResult { id: "toolu_1".into(), text: "User denied this command.".into(), is_error: true },
                Event::ToolResult { id: "toolu_2".into(), text: "a\n[image]".into(), is_error: false },
            ]
        );
    }

    #[test]
    fn questions_and_permissions_become_requests() {
        let ask = json!({ "type": "control_request", "request_id": "r1", "request": {
            "subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": { "questions": [] } } });
        let bash = json!({ "type": "control_request", "request_id": "r2", "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "ls" } } });
        let kinds: Vec<RequestKind> = [ask, bash]
            .iter()
            .flat_map(translate)
            .map(|e| match e {
                Event::Request(r) => r.kind,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(kinds, vec![RequestKind::Questions, RequestKind::Permission]);
    }

    #[test]
    fn stopping_keeps_the_half_written_message_and_hides_the_error() {
        let mut draft = Turn::default();
        let delta = |t: &str| Event::Delta { text: t.into() };
        assert_eq!(draft.settle(delta("Rivers "), true), vec![delta("Rivers ")]);
        assert_eq!(draft.settle(delta("flow"), true), vec![delta("flow")]);
        let stopped = Event::Error { text: "error_during_execution".into() };
        assert_eq!(draft.settle(stopped.clone(), true), vec![Event::Assistant { text: "Rivers flow".into() }]);
        assert_eq!(draft.settle(stopped.clone(), false), vec![stopped], "without Stop the same error is shown");
    }

    fn usage(cost_usd: f64) -> Event {
        Event::Usage {
            cost_usd,
            input_tokens: 2,
            output_tokens: 3,
            cache_read_tokens: 14946,
            cache_write_tokens: 12646,
            duration_ms: 1500,
            model: "claude-haiku-5-5".into(),
        }
    }

    fn result(total_cost_usd: f64) -> Value {
        json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok",
            "duration_ms": 1500, "total_cost_usd": total_cost_usd,
            "usage": { "input_tokens": 2, "output_tokens": 3, "cache_read_input_tokens": 14946, "cache_creation_input_tokens": 12646 },
            "modelUsage": { "claude-haiku-5-5": { "costUSD": total_cost_usd } } })
    }

    #[test]
    fn result_reports_usage_and_ends_the_turn() {
        assert_eq!(translate(&result(0.25)), vec![usage(0.25), Event::Status { running: false }]);
        let failed = translate(&json!({ "type": "result", "is_error": true, "result": "Credit balance is too low" }));
        assert_eq!(failed[0], Event::Error { text: "Credit balance is too low".into() });
        assert_eq!(failed.last(), Some(&Event::Status { running: false }));
    }

    #[test]
    fn cost_is_counted_per_turn_not_as_a_running_total() {
        let mut turn = Turn::default();
        let cost_of = |events: Vec<Event>| match &events[0] {
            Event::Usage { cost_usd, .. } => *cost_usd,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(cost_of(turn.settle(usage(0.25), false)), 0.25);
        assert_eq!(cost_of(turn.settle(usage(0.75), false)), 0.5);
    }
}
