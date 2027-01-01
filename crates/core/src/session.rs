use serde_json::{json, Value};

/// What we remember about one discussion (a conversation with one assistant
/// about one task), besides its transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionMeta {
    pub id: String,
    /// Id of the project (a folder on disk) this session works in.
    pub project: String,
    /// Id of the task being discussed.
    pub task: String,
    /// Id of the stage the discussion was started at (`grilling`, ...).
    pub stage: String,
    /// Name of the backend, as registered in the hub (`claude`, `copilot`).
    pub provider: String,
    pub cwd: String,
    pub title: String,
    /// The backend's own id for this conversation, used to continue it after a restart.
    pub resume_id: Option<String>,
    /// Choices for the provider's options (model, effort, ...), by option id.
    pub settings: Value,
    pub created: u64,
    pub updated: u64,
}

impl SessionMeta {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "project": self.project, "task": self.task, "stage": self.stage,
            "provider": self.provider, "cwd": self.cwd,
            "title": self.title, "provider_session_id": self.resume_id, "settings": self.settings,
            "created": self.created, "updated": self.updated,
        })
    }

    pub fn from_json(v: &Value) -> Option<SessionMeta> {
        Some(SessionMeta {
            id: v["id"].as_str()?.to_string(),
            project: v["project"].as_str().unwrap_or("").to_string(),
            task: v["task"].as_str().unwrap_or("").to_string(),
            stage: v["stage"].as_str().unwrap_or("").to_string(),
            provider: v["provider"].as_str()?.to_string(),
            cwd: v["cwd"].as_str()?.to_string(),
            title: v["title"].as_str().unwrap_or("").to_string(),
            resume_id: v["provider_session_id"].as_str().map(String::from),
            settings: if v["settings"].is_object() { v["settings"].clone() } else { json!({}) },
            created: v["created"].as_u64().unwrap_or(0),
            updated: v["updated"].as_u64().unwrap_or(0),
        })
    }
}
