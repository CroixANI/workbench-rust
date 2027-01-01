//! The HTTP face of the hub. Every route is one line in `route`.
//!
//!   GET  /api/state                          projects, tasks, discussions, assistants, stages
//!   POST /api/tasks                          {folder, title, description}
//!   POST /api/tasks/{project}/{task}         {title?, description?}
//!   GET  /api/tasks/{project}/{task}/prompt/{stage}   the stage prompt filled in with the task
//!   GET  /api/tracker                        the Azure DevOps connection and its query
//!   POST /api/tracker                        {organization, project, query?}
//!   GET  /api/tracker/items                  work items from Azure DevOps (runs `az`)
//!   POST /api/tracker/import                 {id, folder}: make a task out of a work item
//!   POST /api/sessions                       {provider, project, task, stage, settings}
//!   GET  /api/sessions/{id}                  transcript, pending requests, status
//!   POST /api/sessions/{id}/send             {text}
//!   POST /api/sessions/{id}/respond          {request_id, option_id, answers?, message?}
//!   POST /api/sessions/{id}/interrupt
//!   POST /api/sessions/{id}/settings         {option id: value}, e.g. {"model": "opus"}
//!   GET  /api/events                         server-sent events, every hub event

use crate::http;
use crate::{assets, Config};
use serde_json::{json, Value};
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::Duration;
use workbench_core::{Answer, Hub};

type Reply = Result<Value, String>;

/// Only answer to our own address and our own page: this blocks other
/// websites (and DNS rebinding) from reaching the local server.
fn is_ours(request: &http::Request, config: &Config) -> bool {
    let host_ok = request.headers.get("host").is_some_and(|h| config.hosts.contains(h));
    let origin_ok =
        request.headers.get("origin").is_none_or(|o| config.hosts.iter().any(|h| *o == format!("http://{h}")));
    host_ok && origin_ok
}

pub fn handle(hub: &Arc<Hub>, config: &Config, mut stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let Some(request) = http::read_request(&stream)? else { return Ok(()) };

    if !is_ours(&request, config) {
        return send_json(&mut stream, 403, json!({ "error": "forbidden" }));
    }

    let method = request.method.as_str();
    let Some(api_path) = request.path.strip_prefix("/api/") else {
        return match assets::find(&request.path).filter(|_| method == "GET") {
            Some((content_type, body)) => http::respond(&mut stream, 200, content_type, body.as_bytes()),
            None => send_json(&mut stream, 404, json!({ "error": "not found" })),
        };
    };
    let token = request.headers.get("x-workbench-token").map(String::as_str).or(request.query_param("token"));
    if token != Some(config.token.as_str()) {
        let hint = "missing or wrong token; open the link printed in the terminal";
        return send_json(&mut stream, 403, json!({ "error": hint }));
    }

    let segments: Vec<&str> = api_path.split('/').collect();
    if (method, segments.as_slice()) == ("GET", ["events"].as_slice()) {
        return stream_events(hub, stream);
    }
    let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
    match route(hub, config, method, &segments, &body) {
        Some(Ok(reply)) => send_json(&mut stream, 200, reply),
        Some(Err(e)) => send_json(&mut stream, 400, json!({ "error": e })),
        None => send_json(&mut stream, 404, json!({ "error": "not found" })),
    }
}

fn route(hub: &Arc<Hub>, config: &Config, method: &str, segments: &[&str], body: &Value) -> Option<Reply> {
    let ok = |result: Result<(), String>| result.map(|_| json!({ "ok": true }));
    let text = |key: &str| body[key].as_str().unwrap_or("");
    Some(match (method, segments) {
        ("GET", ["state"]) => Ok(state(hub, config)),
        ("POST", ["tasks"]) => {
            let folder = Some(text("folder").trim()).filter(|f| !f.is_empty()).unwrap_or(&config.default_cwd);
            hub.create_task(folder, text("title"), text("description")).map(|task| task.to_json())
        }
        ("POST", ["tasks", project, task]) => hub.update_task(project, task, body).map(|task| task.to_json()),
        ("GET", ["tasks", project, task, "prompt", stage]) => {
            hub.stage_prompt(project, task, stage).map(|text| json!({ "text": text }))
        }
        ("GET", ["tracker"]) => Ok(hub.tracker()),
        ("POST", ["tracker"]) => hub.set_tracker(body),
        ("GET", ["tracker", "items"]) => {
            hub.tracker_items().map(|items| json!({ "items": items.iter().map(|i| i.to_json()).collect::<Vec<_>>() }))
        }
        ("POST", ["tracker", "import"]) => {
            let folder = Some(text("folder").trim()).filter(|f| !f.is_empty()).unwrap_or(&config.default_cwd);
            match body["id"].as_u64() {
                Some(id) => hub.import_item(folder, id).map(|task| task.to_json()),
                None => Err("`id` must be the number of a work item".into()),
            }
        }
        ("POST", ["sessions"]) => hub
            .create(text("provider"), text("project"), text("task"), text("stage"), &body["settings"])
            .map(|meta| meta.to_json()),
        ("GET", ["sessions", id]) => open_session(hub, id),
        ("POST", ["sessions", id, "send"]) => ok(hub.send(id, text("text"))),
        ("POST", ["sessions", id, "respond"]) => ok(respond(hub, id, body)),
        ("POST", ["sessions", id, "interrupt"]) => ok(hub.interrupt(id)),
        ("POST", ["sessions", id, "settings"]) => hub.configure(id, body).map(|meta| meta.to_json()),
        _ => return None,
    })
}

/// Everything the UI needs to draw itself when it starts.
fn state(hub: &Hub, config: &Config) -> Value {
    let sessions: Vec<Value> = hub
        .sessions()
        .into_iter()
        .map(|s| {
            let mut json = s.meta.to_json();
            json["running"] = json!(s.running);
            json["waiting"] = json!(s.waiting);
            json
        })
        .collect();
    json!({
        "projects": hub.projects().iter().map(|p| p.to_json()).collect::<Vec<_>>(),
        "tasks": hub.tasks().iter().map(|t| t.to_json()).collect::<Vec<_>>(),
        "sessions": sessions,
        "providers": hub.providers().iter().map(|p| p.to_json()).collect::<Vec<_>>(),
        "stages": hub.stages().iter().map(|s| s.to_json()).collect::<Vec<_>>(),
        "tracker": hub.tracker(),
        "default_cwd": config.default_cwd,
    })
}

fn open_session(hub: &Hub, id: &str) -> Reply {
    let history = hub.history(id).ok_or("no such session")?;
    Ok(json!({
        "meta": history.meta.to_json(),
        "events": history.events,
        "pending": history.pending,
        "running": history.running,
    }))
}

fn respond(hub: &Arc<Hub>, id: &str, body: &Value) -> Result<(), String> {
    let answer = Answer {
        choice: body["option_id"].as_str().unwrap_or("").to_string(),
        answers: body["answers"].is_object().then(|| body["answers"].clone()),
        message: body["message"].as_str().map(String::from),
    };
    hub.respond(id, body["request_id"].as_str().unwrap_or(""), &answer)
}

fn send_json(stream: &mut TcpStream, status: u16, body: Value) -> io::Result<()> {
    http::respond(stream, status, "application/json", body.to_string().as_bytes())
}

/// Server-sent events: every hub event as one `data:` line, plus a keep-alive.
fn stream_events(hub: &Hub, mut stream: TcpStream) -> io::Result<()> {
    let events = hub.subscribe();
    http::start_event_stream(&mut stream)?;
    loop {
        match events.recv_timeout(Duration::from_secs(15)) {
            Ok(line) => write!(stream, "data: {line}\n\n")?,
            Err(RecvTimeoutError::Timeout) => stream.write_all(b": keep-alive\n\n")?,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        stream.flush()?;
    }
}
