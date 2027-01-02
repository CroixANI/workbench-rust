//! The hub: projects and chats; live fan-out of events to every open UI; and
//! the running provider of each chat.
//!
//! Work items (attaching, searching, the tracker's settings) are in `hub/items.rs`.

mod items;

use crate::azure::AzureConfig;
use crate::chat::{id_of, title_from, Chat, Item};
use crate::config;
use crate::event::Event;
use crate::project::{trim_path, Project};
use crate::provider::{Answer, Provider, ProviderSpec, Sink};
use crate::stages::{self, Filling, Stage};
use crate::store::{OldDiscussion, Store};
use crate::util::now_ms;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Default)]
struct State {
    subscribers: Vec<Sender<String>>,
    projects: BTreeMap<String, Project>,
    /// By id (`WB-41`).
    chats: BTreeMap<String, Chat>,
    /// The highest chat number ever given out.
    counter: u64,
    running: HashSet<String>,
    /// Requests still waiting for the user, per chat, in wire form.
    pending: HashMap<String, Vec<Value>>,
    /// `seq` of the next saved event, per chat; filled on first use.
    next_seq: HashMap<String, u64>,
}

impl State {
    /// The project for a folder, created if this is the first chat there.
    fn project_for(&mut self, path: &str) -> (Project, bool) {
        let path = trim_path(path);
        if let Some(existing) = self.projects.values().find(|p| p.path == path) {
            return (existing.clone(), false);
        }
        let project = Project::for_folder(path, |id| self.projects.contains_key(id));
        self.projects.insert(project.id.clone(), project.clone());
        (project, true)
    }

    fn next_number(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }
}

/// What the user chose on the "new chat" screen, with the first message.
pub struct NewChat {
    pub provider: String,
    /// The project folder the assistant works in.
    pub folder: String,
    pub settings: Value,
    pub text: String,
    /// Id of the stage whose prompt goes with the message; empty for none.
    pub stage: String,
    /// Numbers of the work items to attach before the message is sent.
    pub items: Vec<u64>,
}

pub struct ChatSummary {
    pub chat: Chat,
    pub running: bool,
    /// Requests waiting for the user, in wire form.
    pub pending: Vec<Value>,
}

pub struct History {
    pub chat: Chat,
    pub events: Vec<Value>,
    pub pending: Vec<Value>,
    pub running: bool,
}

pub struct Hub {
    store: Store,
    providers: Vec<ProviderSpec>,
    stages: Vec<Stage>,
    state: Mutex<State>,
    /// The Azure DevOps connection from `config.json`.
    azure: Mutex<AzureConfig>,
    /// Providers that have been started, by chat id.
    live: Mutex<HashMap<String, Box<dyn Provider>>>,
}

impl Hub {
    /// Open the data folder and load what is in it.
    pub fn open(root: PathBuf, providers: Vec<ProviderSpec>) -> io::Result<Arc<Hub>> {
        let stages = stages::load(&root)?;
        let azure = AzureConfig::from_json(&config::read(&root)["azure"]);
        let store = Store::open(root)?;
        let mut state = State::default();
        for project in store.projects() {
            state.projects.insert(project.id.clone(), project);
        }
        for chat in store.chats() {
            state.counter = state.counter.max(chat.number);
            state.chats.insert(chat.id(), chat);
        }
        state.counter = state.counter.max(store.counter());
        adopt_old_discussions(&store, &mut state)?;
        Ok(Arc::new(Hub {
            store,
            providers,
            stages,
            state: Mutex::new(state),
            azure: Mutex::new(azure),
            live: Mutex::new(HashMap::new()),
        }))
    }

    pub fn providers(&self) -> &[ProviderSpec] {
        &self.providers
    }

    pub fn stages(&self) -> &[Stage] {
        &self.stages
    }

    fn provider(&self, name: &str) -> Result<&ProviderSpec, String> {
        self.providers.iter().find(|p| p.name == name).ok_or_else(|| format!("assistant `{name}` is not available"))
    }

    fn stage(&self, id: &str) -> Result<&Stage, String> {
        self.stages.iter().find(|s| s.id == id).ok_or_else(|| format!("unknown stage `{id}`"))
    }

    /// Every event from now on, as JSON lines.
    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.state.lock().unwrap().subscribers.push(tx);
        rx
    }

    pub fn projects(&self) -> Vec<Project> {
        self.state.lock().unwrap().projects.values().cloned().collect()
    }

    /// Remember a folder as a project. Asking again for the same folder returns the same project.
    pub fn add_project(&self, folder: &str) -> Result<Project, String> {
        check_folder(folder)?;
        let (project, created) = self.state.lock().unwrap().project_for(folder);
        if created {
            self.store.save_project(&project).map_err(|e| format!("cannot save project: {e}"))?;
            self.emit("", Event::Project { project: project.to_json() });
        }
        Ok(project)
    }

    /// All chats, most recently used first.
    pub fn chats(&self) -> Vec<ChatSummary> {
        let st = self.state.lock().unwrap();
        let mut list: Vec<ChatSummary> = st
            .chats
            .iter()
            .map(|(id, chat)| ChatSummary {
                chat: chat.clone(),
                running: st.running.contains(id),
                pending: st.pending.get(id).cloned().unwrap_or_default(),
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.chat.updated));
        list
    }

    pub fn chat(&self, id: &str) -> Option<Chat> {
        self.state.lock().unwrap().chats.get(id).cloned()
    }

    /// The number the next chat will get.
    pub fn next_number(&self) -> u64 {
        self.state.lock().unwrap().counter + 1
    }

    /// The folder that belongs to a chat; the assistant may keep files there.
    pub fn chat_folder(&self, id: &str) -> PathBuf {
        self.store.chat_dir(crate::chat::number_of(id).unwrap_or(0))
    }

    /// Start a chat with its first message. The chat exists at once; attaching
    /// the chosen work items and sending the message happen in the background,
    /// because asking the tracker takes seconds.
    pub fn start(self: &Arc<Self>, new: NewChat) -> Result<Chat, String> {
        let text = new.text.trim().to_string();
        if text.is_empty() {
            return Err("empty message".into());
        }
        validate_settings(self.provider(&new.provider)?, &new.settings)?;
        if !new.stage.is_empty() {
            self.stage(&new.stage)?;
        }
        let project = self.add_project(&new.folder)?;
        let chat = self.create(&new, &project, &text)?;
        let id = chat.id();
        self.emit(&id, Event::Status { running: true });
        let hub = self.clone();
        thread::spawn(move || {
            hub.attach_before_first_message(&id, &new.items, &text);
            let _ = hub.deliver(&id, &text, &new.stage);
            hub.suggest_mentioned(&id, &text);
        });
        Ok(chat)
    }

    fn create(&self, new: &NewChat, project: &Project, text: &str) -> Result<Chat, String> {
        let now = now_ms();
        let number = self.state.lock().unwrap().next_number();
        self.store.save_counter(number).map_err(|e| format!("cannot save the chat counter: {e}"))?;
        let title = Some(title_from(text)).filter(|t| !t.is_empty()).unwrap_or_else(|| id_of(number));
        let chat = Chat {
            number,
            title,
            project: project.id.clone(),
            provider: new.provider.clone(),
            cwd: project.path.clone(),
            resume_id: None,
            settings: if new.settings.is_object() { new.settings.clone() } else { json!({}) },
            items: Vec::new(),
            settled: false,
            cost_usd: 0.0,
            created: now,
            updated: now,
        };
        self.state.lock().unwrap().chats.insert(chat.id(), chat.clone());
        self.publish(&chat);
        Ok(chat)
    }

    pub fn history(&self, id: &str) -> Option<History> {
        let chat = self.chat(id)?;
        let events = self.store.transcript(chat.number);
        let st = self.state.lock().unwrap();
        Some(History {
            chat,
            events,
            pending: st.pending.get(id).cloned().unwrap_or_default(),
            running: st.running.contains(id),
        })
    }

    /// Record an event and deliver it to every open UI.
    pub fn emit(&self, chat: &str, event: Event) {
        let mut wire = event.to_json(chat, now_ms());
        {
            let mut st = self.state.lock().unwrap();
            if event.is_saved() {
                let Some(number) = st.chats.get(chat).map(|c| c.number) else { return };
                let seq = match st.next_seq.get(chat) {
                    Some(next) => *next,
                    None => self.store.transcript_len(number),
                };
                st.next_seq.insert(chat.to_string(), seq + 1);
                wire["seq"] = json!(seq);
                if let Err(e) = self.store.append(number, &wire.to_string()) {
                    eprintln!("workbench: cannot write transcript for {chat}: {e}");
                }
            }
            let line = wire.to_string();
            track(&mut st, chat, &event, wire);
            st.subscribers.retain(|tx| tx.send(line.clone()).is_ok());
        }
        if let Event::Usage { cost_usd, .. } = event {
            self.update(chat, |c| c.cost_usd += cost_usd);
        }
    }

    /// Send the user's next message, optionally with a stage's prompt.
    pub fn send(self: &Arc<Self>, id: &str, text: &str, stage: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("empty message".into());
        }
        self.chat(id).ok_or("no such chat")?;
        if !stage.is_empty() {
            self.stage(stage)?;
        }
        self.ensure_idle(id)?;
        self.emit(id, Event::Status { running: true });
        self.deliver(id, text, stage)
    }

    /// Hand a message to the assistant. The chat is already marked as working.
    fn deliver(self: &Arc<Self>, id: &str, text: &str, stage: &str) -> Result<(), String> {
        let sent = self.compose(id, text, stage).and_then(|sent| {
            self.update(id, |chat| {
                chat.updated = now_ms();
                chat.items.iter_mut().for_each(|item| item.announced = true);
            });
            let shown = Some(sent.clone()).filter(|sent| sent != text);
            self.emit(id, Event::User { text: text.to_string(), sent: shown });
            self.with_provider(id, |p| p.send(&sent))
        });
        if let Err(e) = &sent {
            self.emit(id, Event::Error { text: e.clone() });
            self.emit(id, Event::Status { running: false });
        }
        sent
    }

    /// What the assistant receives: the message, inside the stage's prompt when
    /// one was chosen, followed by the work items it has not been told about.
    fn compose(&self, id: &str, text: &str, stage: &str) -> Result<String, String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        let folder = self.store.chat_dir(chat.number);
        let mut sent = match stage {
            "" => text.to_string(),
            stage => {
                let filling = Filling { id, title: &chat.title, message: text, folder: &folder };
                stages::render(self.stage(stage)?, &filling)?
            }
        };
        let unannounced: Vec<&Item> = chat.items.iter().filter(|item| !item.announced).collect();
        if !unannounced.is_empty() {
            sent.push_str("\n\nWork items attached to this chat (each file holds the item's full text):");
            for item in unannounced {
                let file = self.store.item_path(chat.number, item.id);
                sent.push_str(&format!("\n- {} {} \"{}\": {}", item.kind, item.id, item.title, file.display()));
            }
        }
        Ok(sent)
    }

    pub fn respond(self: &Arc<Self>, id: &str, request_id: &str, answer: &Answer) -> Result<(), String> {
        self.with_provider(id, |p| p.respond(request_id, answer))
    }

    pub fn interrupt(self: &Arc<Self>, id: &str) -> Result<(), String> {
        self.with_provider(id, |p| p.interrupt())
    }

    /// Change a chat's options (`{option id: value}`); they apply from the next turn.
    pub fn configure(&self, id: &str, changes: &Value) -> Result<Chat, String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        self.ensure_idle(id)?;
        validate_settings(self.provider(&chat.provider)?, changes)?;
        let changes = changes.as_object().ok_or("settings must be an object")?;
        self.update(id, |chat| {
            for (key, value) in changes {
                chat.settings[key.as_str()] = value.clone();
            }
        });
        if let Some(provider) = self.live.lock().unwrap().get_mut(id) {
            provider.reconfigure();
        }
        self.chat(id).ok_or_else(|| "no such chat".to_string())
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<Chat, String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("a chat needs a title".into());
        }
        self.update(id, |chat| chat.title = title.to_string());
        self.chat(id).ok_or_else(|| "no such chat".to_string())
    }

    /// Hide a chat from the main list, or bring it back. Nothing is deleted.
    pub fn settle(&self, id: &str, settled: bool) -> Result<Chat, String> {
        self.update(id, |chat| chat.settled = settled);
        self.chat(id).ok_or_else(|| "no such chat".to_string())
    }

    /// Delete a chat and its folder with every file in it. This cannot be undone.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        if let Some(mut provider) = self.live.lock().unwrap().remove(id) {
            provider.reconfigure();
        }
        {
            let mut st = self.state.lock().unwrap();
            st.chats.remove(id);
            st.running.remove(id);
            st.pending.remove(id);
            st.next_seq.remove(id);
        }
        self.store.remove_chat(chat.number).map_err(|e| format!("cannot delete the chat's folder: {e}"))?;
        self.emit(id, Event::Removed);
        Ok(())
    }

    pub(crate) fn set_resume_id(&self, id: &str, resume_id: &str) {
        if self.chat(id).is_some_and(|c| c.resume_id.as_deref() != Some(resume_id)) {
            self.update(id, |chat| chat.resume_id = Some(resume_id.to_string()));
        }
    }

    fn ensure_idle(&self, id: &str) -> Result<(), String> {
        match self.state.lock().unwrap().running.contains(id) {
            true => Err("this chat is still working; wait or press Stop".into()),
            false => Ok(()),
        }
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Chat)) {
        let chat = {
            let mut st = self.state.lock().unwrap();
            let Some(chat) = st.chats.get_mut(id) else { return };
            change(chat);
            chat.clone()
        };
        self.publish(&chat);
    }

    fn publish(&self, chat: &Chat) {
        if let Err(e) = self.store.save_chat(chat) {
            eprintln!("workbench: cannot save chat {}: {e}", chat.id());
        }
        self.emit(&chat.id(), Event::Chat { chat: chat.to_json() });
    }

    fn with_provider(
        self: &Arc<Self>,
        id: &str,
        run: impl FnOnce(&mut dyn Provider) -> Result<(), String>,
    ) -> Result<(), String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        let mut live = self.live.lock().unwrap();
        if !live.contains_key(id) {
            let spec = self.provider(&chat.provider)?;
            live.insert(id.to_string(), (spec.build)(Sink::new(self.clone(), id.to_string())));
        }
        run(live.get_mut(id).unwrap().as_mut())
    }
}

/// Keep what the hub must remember between events: who is working and which
/// requests wait for the user.
fn track(st: &mut State, chat: &str, event: &Event, wire: Value) {
    match event {
        Event::Status { running: true } => {
            st.running.insert(chat.to_string());
        }
        Event::Status { running: false } => {
            st.running.remove(chat);
        }
        Event::Request(_) => st.pending.entry(chat.to_string()).or_default().push(wire),
        Event::RequestDone { request_id } => {
            if let Some(list) = st.pending.get_mut(chat) {
                list.retain(|r| r["request_id"] != request_id.as_str());
            }
        }
        _ => {}
    }
}

/// Every discussion from the time a task had several becomes a chat of its own,
/// with the task's title and, when the task came from the tracker, its work item.
fn adopt_old_discussions(store: &Store, state: &mut State) -> io::Result<()> {
    for old in store.old_discussions() {
        let number = state.next_number();
        let Some(chat) = chat_from(&old, number) else { continue };
        store.adopt(&old, &chat)?;
        state.chats.insert(chat.id(), chat);
    }
    store.save_counter(state.counter)
}

fn chat_from(old: &OldDiscussion, number: u64) -> Option<Chat> {
    let (task, session) = (&old.task, &old.session);
    let source = &task["source"];
    let item = source["id"].as_u64().filter(|_| source["kind"] == "azure").map(|id| Item {
        id,
        kind: source["type"].as_str().unwrap_or("").to_string(),
        title: task["title"].as_str().unwrap_or("").to_string(),
        state: source["state"].as_str().unwrap_or("").to_string(),
        url: source["url"].as_str().unwrap_or("").to_string(),
        announced: true,
    });
    Some(Chat {
        number,
        title: task["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Untitled").to_string(),
        project: task["project"].as_str()?.to_string(),
        provider: session["provider"].as_str()?.to_string(),
        cwd: session["cwd"].as_str()?.to_string(),
        resume_id: session["provider_session_id"].as_str().map(String::from),
        settings: if session["settings"].is_object() { session["settings"].clone() } else { json!({}) },
        items: item.into_iter().collect(),
        settled: false,
        cost_usd: 0.0,
        created: session["created"].as_u64().unwrap_or(0),
        updated: session["updated"].as_u64().unwrap_or(0),
    })
}

fn check_folder(folder: &str) -> Result<(), String> {
    let path = Path::new(folder);
    if !path.is_absolute() || !path.is_dir() {
        return Err(format!("`{folder}` is not an absolute path to an existing folder"));
    }
    Ok(())
}

/// Every key must be one of the provider's options and every value one of its choices.
fn validate_settings(spec: &ProviderSpec, settings: &Value) -> Result<(), String> {
    let Some(settings) = settings.as_object() else {
        return if settings.is_null() { Ok(()) } else { Err("settings must be an object".into()) };
    };
    for (key, value) in settings {
        let option = spec.options.iter().find(|o| o.id == key).ok_or_else(|| format!("unknown setting `{key}`"))?;
        if !option.choices.iter().any(|c| value.as_str() == Some(c.value)) {
            let given = value.as_str().map(String::from).unwrap_or_else(|| value.to_string());
            return Err(format!("`{given}` is not a valid {}", option.label.to_lowercase()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
