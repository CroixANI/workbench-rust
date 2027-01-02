//! The HTTP face of the hub. Every route is one line in `route`.
//!
//!   GET  /api/state                     projects, chats, assistants, stages, the tracker
//!   POST /api/projects                  {folder}: remember a folder as a project
//!   POST /api/chats                     {provider, folder, settings, text, stage?, items?}: start a chat
//!   GET  /api/chats/{id}                transcript, pending requests, status
//!   POST /api/chats/{id}/send           {text, stage?}
//!   POST /api/chats/{id}/respond        {request_id, option_id, answers?, message?}
//!   POST /api/chats/{id}/interrupt
//!   POST /api/chats/{id}/settings       {option id: value}, e.g. {"model": "opus"}
//!   POST /api/chats/{id}/rename         {title}
//!   POST /api/chats/{id}/settle         {settled}
//!   POST /api/chats/{id}/remove         deletes the chat and its folder
//!   POST /api/chats/{id}/attach         {item}: attach a work item (runs `az`)
//!   POST /api/chats/{id}/detach         {item}
//!   POST /api/chats/{id}/reveal         show the chat's folder in the file manager
//!   GET  /api/tracker                   the Azure DevOps connection
//!   POST /api/tracker                   {organization, project}
//!   POST /api/tracker/search            {text}: work items by title or number (runs `az`)
//!   GET  /api/events                    server-sent events, every hub event

use crate::http;
use crate::{assets, Config};
use serde_json::{json, Value};
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::Duration;
use workbench_core::{Answer, ChatSummary, Hub, NewChat};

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
    let text = |key: &str| body[key].as_str().unwrap_or("");
    Some(match (method, segments) {
        ("GET", ["state"]) => Ok(state(hub, config)),
        ("POST", ["projects"]) => hub.add_project(text("folder").trim()).map(|project| project.to_json()),
        ("POST", ["chats"]) => hub.start(new_chat(body)).map(|chat| chat.to_json()),
        ("GET", ["chats", id]) => open_chat(hub, id),
        ("POST", ["chats", id, action]) => return chat_action(hub, id, action, body),
        ("GET", ["tracker"]) => Ok(hub.tracker()),
        ("POST", ["tracker"]) => hub.set_tracker(body),
        ("POST", ["tracker", "search"]) => hub
            .search_items(text("text"))
            .map(|items| json!({ "items": items.iter().map(|i| i.to_json()).collect::<Vec<_>>() })),
        _ => return None,
    })
}

fn chat_action(hub: &Arc<Hub>, id: &str, action: &str, body: &Value) -> Option<Reply> {
    let ok = |result: Result<(), String>| result.map(|_| json!({ "ok": true }));
    let text = |key: &str| body[key].as_str().unwrap_or("");
    let item = || body["item"].as_u64().ok_or_else(|| "`item` must be the number of a work item".to_string());
    Some(match action {
        "send" => ok(hub.send(id, text("text"), text("stage"))),
        "respond" => ok(respond(hub, id, body)),
        "interrupt" => ok(hub.interrupt(id)),
        "settings" => hub.configure(id, body).map(|chat| chat.to_json()),
        "rename" => hub.rename(id, text("title")).map(|chat| chat.to_json()),
        "settle" => hub.settle(id, body["settled"].as_bool().unwrap_or(true)).map(|chat| chat.to_json()),
        "remove" => ok(hub.remove(id)),
        "attach" => item().and_then(|item| hub.attach(id, item)).map(|chat| chat.to_json()),
        "detach" => item().and_then(|item| hub.detach(id, item)).map(|chat| chat.to_json()),
        "reveal" => ok(reveal(hub, id)),
        _ => return None,
    })
}

fn new_chat(body: &Value) -> NewChat {
    let text = |key: &str| body[key].as_str().unwrap_or("").to_string();
    NewChat {
        provider: text("provider"),
        folder: text("folder").trim().to_string(),
        settings: body["settings"].clone(),
        text: text("text"),
        stage: text("stage"),
        items: body["items"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect(),
    }
}

fn reveal(hub: &Hub, id: &str) -> Result<(), String> {
    hub.chat(id).ok_or("no such chat")?;
    crate::open_outside(&hub.chat_folder(id).to_string_lossy());
    Ok(())
}

fn summary(s: &ChatSummary) -> Value {
    let mut json = s.chat.to_json();
    json["running"] = json!(s.running);
    json["pending"] = json!(s.pending);
    json
}

/// Everything the UI needs to draw itself when it starts.
fn state(hub: &Hub, config: &Config) -> Value {
    json!({
        "projects": hub.projects().iter().map(|p| p.to_json()).collect::<Vec<_>>(),
        "chats": hub.chats().iter().map(summary).collect::<Vec<_>>(),
        "providers": hub.providers().iter().map(|p| p.to_json()).collect::<Vec<_>>(),
        "stages": hub.stages().iter().map(|s| s.to_json()).collect::<Vec<_>>(),
        "tracker": hub.tracker(),
        "next_number": hub.next_number(),
        "chats_folder": hub.chat_folder("").parent().map(|p| p.to_string_lossy().into_owned()),
        "default_cwd": config.default_cwd,
    })
}

fn open_chat(hub: &Hub, id: &str) -> Reply {
    let history = hub.history(id).ok_or("no such chat")?;
    Ok(json!({
        "chat": history.chat.to_json(),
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
