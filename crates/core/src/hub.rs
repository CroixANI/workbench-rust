//! The hub: projects, tasks and their discussions; live fan-out of events to
//! every open UI; and the running provider of each discussion.
//!
//! In code a discussion is a "session": one conversation with one assistant.

use crate::azure::{self, AzureConfig, WorkItem};
use crate::config;
use crate::event::Event;
use crate::project::{trim_path, Project};
use crate::provider::{Answer, Provider, ProviderSpec, Sink};
use crate::session::SessionMeta;
use crate::stages::{self, Stage};
use crate::store::Store;
use crate::task::{next_local_id, Task};
use crate::util::{now_ms, random_hex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

type TaskKey = (String, String); // (project id, task id)

#[derive(Default)]
struct State {
    subscribers: Vec<Sender<String>>,
    projects: BTreeMap<String, Project>,
    tasks: BTreeMap<TaskKey, Task>,
    sessions: BTreeMap<String, SessionMeta>,
    running: HashSet<String>,
    /// Requests still waiting for the user, per session, in wire form.
    pending: HashMap<String, Vec<Value>>,
    /// `seq` of the next saved event, per session; filled on first use.
    next_seq: HashMap<String, u64>,
}

impl State {
    /// The project for a folder, created if this is the first task there.
    fn project_for(&mut self, path: &str) -> (Project, bool) {
        let path = trim_path(path);
        if let Some(existing) = self.projects.values().find(|p| p.path == path) {
            return (existing.clone(), false);
        }
        let project = Project::for_folder(path, |id| self.projects.contains_key(id));
        self.projects.insert(project.id.clone(), project.clone());
        (project, true)
    }

    fn new_local_task(&mut self, project: &str, title: &str, description: &str) -> Task {
        let taken = self.tasks.keys().filter(|(p, _)| p == project).map(|(_, id)| id.as_str());
        let id = next_local_id(taken);
        self.new_task(project, id, title, description, json!({ "kind": "local" }))
    }

    fn new_task(&mut self, project: &str, id: String, title: &str, description: &str, source: Value) -> Task {
        let now = now_ms();
        let task = Task {
            id,
            project: project.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            source,
            created: now,
            updated: now,
        };
        self.tasks.insert((task.project.clone(), task.id.clone()), task.clone());
        task
    }
}

pub struct SessionSummary {
    pub meta: SessionMeta,
    pub running: bool,
    pub waiting: bool,
}

pub struct History {
    pub meta: SessionMeta,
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
    /// Providers that have been started, by session id.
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
            for task in store.tasks(&project.id) {
                for meta in store.sessions(&task) {
                    state.sessions.insert(meta.id.clone(), meta);
                }
                state.tasks.insert((task.project.clone(), task.id.clone()), task);
            }
            state.projects.insert(project.id.clone(), project);
        }
        adopt_orphans(&store, &mut state)?;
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

    /// Every event from now on, as JSON lines.
    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.state.lock().unwrap().subscribers.push(tx);
        rx
    }

    pub fn projects(&self) -> Vec<Project> {
        self.state.lock().unwrap().projects.values().cloned().collect()
    }

    /// All tasks, most recently touched first.
    pub fn tasks(&self) -> Vec<Task> {
        let mut list: Vec<Task> = self.state.lock().unwrap().tasks.values().cloned().collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.updated));
        list
    }

    pub fn task(&self, project: &str, id: &str) -> Option<Task> {
        self.state.lock().unwrap().tasks.get(&(project.to_string(), id.to_string())).cloned()
    }

    /// All discussions, most recently used first.
    pub fn sessions(&self) -> Vec<SessionSummary> {
        let st = self.state.lock().unwrap();
        let mut list: Vec<SessionSummary> = st
            .sessions
            .values()
            .map(|meta| SessionSummary {
                meta: meta.clone(),
                running: st.running.contains(&meta.id),
                waiting: st.pending.get(&meta.id).is_some_and(|p| !p.is_empty()),
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.meta.updated));
        list
    }

    pub fn session(&self, id: &str) -> Option<SessionMeta> {
        self.state.lock().unwrap().sessions.get(id).cloned()
    }

    /// Add a task typed in by hand. The folder becomes a project on first use.
    pub fn create_task(&self, folder: &str, title: &str, description: &str) -> Result<Task, String> {
        self.add_task(folder, title, description, None)
    }

    /// The Azure DevOps connection, and the query that will be run.
    pub fn tracker(&self) -> Value {
        let azure = self.azure.lock().unwrap().clone();
        let mut json = azure.to_json();
        json["configured"] = json!(azure.is_set());
        json["default_query"] = json!(azure::default_query(&azure.project));
        json
    }

    /// Save the Azure DevOps connection (`{organization, project, query?}`) to `config.json`.
    /// A query equal to the default is saved as empty, so it keeps following the default.
    pub fn set_tracker(&self, settings: &Value) -> Result<Value, String> {
        let mut azure = AzureConfig::from_json(settings);
        azure.validate()?;
        if azure.query == azure::default_query(&azure.project) {
            azure.query.clear();
        }
        config::set(self.store.root(), "azure", azure.to_json())
            .map_err(|e| format!("cannot save config.json: {e}"))?;
        *self.azure.lock().unwrap() = azure;
        Ok(self.tracker())
    }

    fn tracker_config(&self) -> Result<AzureConfig, String> {
        let azure = self.azure.lock().unwrap().clone();
        if !azure.is_set() {
            return Err("Azure DevOps is not set up yet".into());
        }
        Ok(azure)
    }

    /// Work items from Azure DevOps. Runs `az`, so it takes a few seconds.
    pub fn tracker_items(&self) -> Result<Vec<WorkItem>, String> {
        azure::list(&self.tracker_config()?)
    }

    /// Make a task out of a work item, as the item is right now. Asking again
    /// for an item that already is a task returns that task unchanged.
    pub fn import_item(&self, folder: &str, id: u64) -> Result<Task, String> {
        let azure = self.tracker_config()?;
        let known = self.state.lock().unwrap().tasks.values().find(|t| from_item(t, &azure, id)).cloned();
        if let Some(task) = known {
            return Ok(task);
        }
        check_folder(folder)?;
        let item = azure::show(&azure, id)?;
        self.add_task(folder, &item.title, &item.description, Some((item.id.to_string(), item.source(&azure))))
    }

    /// `tracked` is the tracker's own id and the task's source; without it the task is local.
    fn add_task(
        &self,
        folder: &str,
        title: &str,
        description: &str,
        tracked: Option<(String, Value)>,
    ) -> Result<Task, String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("a task needs a title".into());
        }
        check_folder(folder)?;
        let (project, created, task) = {
            let mut st = self.state.lock().unwrap();
            let (project, created) = st.project_for(folder);
            let task = match tracked {
                None => st.new_local_task(&project.id, title, description.trim()),
                Some((id, _)) if st.tasks.contains_key(&(project.id.clone(), id.clone())) => {
                    return Err(format!("this project already has a task {id}"));
                }
                Some((id, source)) => st.new_task(&project.id, id, title, description.trim(), source),
            };
            (project, created, task)
        };
        if created {
            self.store.save_project(&project).map_err(|e| format!("cannot save project: {e}"))?;
            self.emit("", Event::Project { project: project.to_json() });
        }
        self.publish_task(&task);
        Ok(task)
    }

    /// Change a task's title or description (`{title?, description?}`).
    pub fn update_task(&self, project: &str, id: &str, changes: &Value) -> Result<Task, String> {
        let task = {
            let mut st = self.state.lock().unwrap();
            let task = st.tasks.get_mut(&(project.to_string(), id.to_string())).ok_or("no such task")?;
            if let Some(title) = changes["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                task.title = title.to_string();
            }
            if let Some(description) = changes["description"].as_str() {
                task.description = description.trim().to_string();
            }
            task.updated = now_ms();
            task.clone()
        };
        self.publish_task(&task);
        Ok(task)
    }

    /// The prompt that starts a discussion of this task at this stage.
    pub fn stage_prompt(&self, project: &str, task: &str, stage: &str) -> Result<String, String> {
        let task = self.task(project, task).ok_or("no such task")?;
        let stage = self.stages.iter().find(|s| s.id == stage).ok_or_else(|| format!("unknown stage `{stage}`"))?;
        stages::render(stage, &task, &self.store.task_dir(&task.project, &task.id))
    }

    /// Start a discussion of a task with one assistant.
    pub fn create(
        &self,
        provider: &str,
        project: &str,
        task: &str,
        stage: &str,
        settings: &Value,
    ) -> Result<SessionMeta, String> {
        let spec = self.provider(provider)?;
        validate_settings(spec, settings)?;
        let task = self.task(project, task).ok_or("no such task")?;
        let folder =
            self.state.lock().unwrap().projects.get(project).map(|p| p.path.clone()).ok_or("no such project")?;
        let now = now_ms();
        let meta = SessionMeta {
            id: random_hex(1),
            project: task.project.clone(),
            task: task.id.clone(),
            stage: stage.to_string(),
            provider: provider.to_string(),
            cwd: folder,
            title: String::new(),
            resume_id: None,
            settings: if settings.is_object() { settings.clone() } else { json!({}) },
            created: now,
            updated: now,
        };
        self.state.lock().unwrap().sessions.insert(meta.id.clone(), meta.clone());
        self.publish(&meta);
        Ok(meta)
    }

    pub fn history(&self, id: &str) -> Option<History> {
        let meta = self.session(id)?;
        let events = self.store.transcript(&meta);
        let st = self.state.lock().unwrap();
        Some(History {
            meta,
            events,
            pending: st.pending.get(id).cloned().unwrap_or_default(),
            running: st.running.contains(id),
        })
    }

    /// Record an event and deliver it to every open UI.
    pub fn emit(&self, session: &str, event: Event) {
        let mut wire = event.to_json(session, now_ms());
        let mut st = self.state.lock().unwrap();
        if event.is_saved() {
            let Some(meta) = st.sessions.get(session).cloned() else { return };
            let seq = match st.next_seq.get(session) {
                Some(next) => *next,
                None => self.store.transcript_len(&meta),
            };
            st.next_seq.insert(session.to_string(), seq + 1);
            wire["seq"] = json!(seq);
            if let Err(e) = self.store.append(&meta, &wire.to_string()) {
                eprintln!("workbench: cannot write transcript for {session}: {e}");
            }
        }
        let line = wire.to_string();
        match &event {
            Event::Status { running: true } => {
                st.running.insert(session.to_string());
            }
            Event::Status { running: false } => {
                st.running.remove(session);
            }
            Event::Request(_) => st.pending.entry(session.to_string()).or_default().push(wire),
            Event::RequestDone { request_id } => {
                if let Some(list) = st.pending.get_mut(session) {
                    list.retain(|r| r["request_id"] != request_id.as_str());
                }
            }
            _ => {}
        }
        st.subscribers.retain(|tx| tx.send(line.clone()).is_ok());
    }

    pub fn send(self: &Arc<Self>, id: &str, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("empty message".into());
        }
        self.ensure_idle(id)?;
        self.update(id, |meta| meta.updated = now_ms());
        self.emit(id, Event::User { text: text.to_string() });
        self.emit(id, Event::Status { running: true });
        let sent = self.with_provider(id, |p| p.send(text));
        if let Err(e) = &sent {
            self.emit(id, Event::Error { text: e.clone() });
            self.emit(id, Event::Status { running: false });
        }
        sent
    }

    pub fn respond(self: &Arc<Self>, id: &str, request_id: &str, answer: &Answer) -> Result<(), String> {
        self.with_provider(id, |p| p.respond(request_id, answer))
    }

    pub fn interrupt(self: &Arc<Self>, id: &str) -> Result<(), String> {
        self.with_provider(id, |p| p.interrupt())
    }

    /// Change session options (`{option id: value}`); they apply from the next turn.
    pub fn configure(&self, id: &str, changes: &Value) -> Result<SessionMeta, String> {
        let meta = self.session(id).ok_or("no such session")?;
        self.ensure_idle(id)?;
        validate_settings(self.provider(&meta.provider)?, changes)?;
        let changes = changes.as_object().ok_or("settings must be an object")?;
        self.update(id, |meta| {
            for (key, value) in changes {
                meta.settings[key.as_str()] = value.clone();
            }
        });
        if let Some(provider) = self.live.lock().unwrap().get_mut(id) {
            provider.reconfigure();
        }
        self.session(id).ok_or_else(|| "no such session".to_string())
    }

    pub(crate) fn task_folder(&self, session: &str) -> Option<String> {
        let meta = self.session(session)?;
        Some(self.store.task_dir(&meta.project, &meta.task).to_string_lossy().into_owned())
    }

    pub(crate) fn set_resume_id(&self, id: &str, resume_id: &str) {
        if self.session(id).is_some_and(|s| s.resume_id.as_deref() != Some(resume_id)) {
            self.update(id, |meta| meta.resume_id = Some(resume_id.to_string()));
        }
    }

    fn ensure_idle(&self, id: &str) -> Result<(), String> {
        match self.state.lock().unwrap().running.contains(id) {
            true => Err("this discussion is still working; wait or press Stop".into()),
            false => Ok(()),
        }
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut SessionMeta)) {
        let meta = {
            let mut st = self.state.lock().unwrap();
            let Some(meta) = st.sessions.get_mut(id) else { return };
            change(meta);
            meta.clone()
        };
        self.publish(&meta);
    }

    fn publish(&self, meta: &SessionMeta) {
        if let Err(e) = self.store.save_session(meta) {
            eprintln!("workbench: cannot save discussion {}: {e}", meta.id);
        }
        self.emit(&meta.id, Event::Session { meta: meta.to_json() });
    }

    fn publish_task(&self, task: &Task) {
        if let Err(e) = self.store.save_task(task) {
            eprintln!("workbench: cannot save task {}: {e}", task.id);
        }
        self.emit("", Event::Task { task: task.to_json() });
    }

    fn with_provider(
        self: &Arc<Self>,
        id: &str,
        run: impl FnOnce(&mut dyn Provider) -> Result<(), String>,
    ) -> Result<(), String> {
        let meta = self.session(id).ok_or("no such session")?;
        let mut live = self.live.lock().unwrap();
        if !live.contains_key(id) {
            let spec = self.provider(&meta.provider)?;
            live.insert(id.to_string(), (spec.build)(Sink::new(self.clone(), id.to_string())));
        }
        run(live.get_mut(id).unwrap().as_mut())
    }
}

/// Conversations from before tasks existed each become a task of their own.
fn adopt_orphans(store: &Store, state: &mut State) -> io::Result<()> {
    for mut orphan in store.orphans() {
        let (project, created) = state.project_for(&orphan.meta.cwd);
        if created {
            store.save_project(&project)?;
        }
        let title = if orphan.meta.title.is_empty() { "Untitled" } else { orphan.meta.title.as_str() };
        let task = state.new_local_task(&project.id, title, "");
        store.save_task(&task)?;
        orphan.meta.project = project.id;
        orphan.meta.task = task.id;
        store.adopt(&orphan)?;
        state.sessions.insert(orphan.meta.id.clone(), orphan.meta);
    }
    Ok(())
}

fn check_folder(folder: &str) -> Result<(), String> {
    let path = Path::new(folder);
    if !path.is_absolute() || !path.is_dir() {
        return Err(format!("`{folder}` is not an absolute path to an existing folder"));
    }
    Ok(())
}

/// Was this task made from work item `id` of this Azure DevOps organization?
fn from_item(task: &Task, azure: &AzureConfig, id: u64) -> bool {
    let source = &task.source;
    source["kind"] == "azure"
        && source["id"].as_u64() == Some(id)
        && source["organization"] == azure.organization.as_str()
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
