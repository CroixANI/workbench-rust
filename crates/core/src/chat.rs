//! A chat is the task: one conversation with one assistant about one piece of
//! work. It always has a number (`WB-41`) and a folder of its own, and may have
//! work items from the tracker attached to it, now or later.

use serde_json::{json, Value};

/// A work item attached to a chat. Only what is needed to show it and find it
/// again; its description is kept as a file in the chat's folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    /// Task, Feature, Product Backlog Item, Bug, Epic, ...
    pub kind: String,
    pub title: String,
    pub state: String,
    pub url: String,
    /// Whether the assistant has been told about this item yet.
    pub announced: bool,
}

impl Item {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "kind": self.kind, "title": self.title, "state": self.state, "url": self.url,
            "announced": self.announced,
        })
    }

    pub fn from_json(v: &Value) -> Option<Item> {
        Some(Item {
            id: v["id"].as_u64()?,
            kind: v["kind"].as_str().unwrap_or("").to_string(),
            title: v["title"].as_str().unwrap_or("").to_string(),
            state: v["state"].as_str().unwrap_or("").to_string(),
            url: v["url"].as_str().unwrap_or("").to_string(),
            announced: v["announced"].as_bool().unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub number: u64,
    pub title: String,
    /// Id of the project (a folder on disk) the assistant works in.
    pub project: String,
    /// Name of the backend, as registered in the hub (`claude`, `copilot`).
    pub provider: String,
    pub cwd: String,
    /// The backend's own id for this conversation, used to continue it after a restart.
    pub resume_id: Option<String>,
    /// Choices for the provider's options (model, effort, ...), by option id.
    pub settings: Value,
    pub items: Vec<Item>,
    /// Hidden from the main list; nothing is deleted.
    pub settled: bool,
    /// The sum of what the turns reported. For subscription logins an estimate.
    pub cost_usd: f64,
    pub created: u64,
    pub updated: u64,
}

/// `WB-41` for chat number 41.
pub fn id_of(number: u64) -> String {
    format!("WB-{number}")
}

pub fn number_of(id: &str) -> Option<u64> {
    id.strip_prefix("WB-")?.parse().ok()
}

impl Chat {
    pub fn id(&self) -> String {
        id_of(self.number)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id(), "number": self.number, "title": self.title, "project": self.project,
            "provider": self.provider, "cwd": self.cwd, "provider_session_id": self.resume_id,
            "settings": self.settings, "items": self.items.iter().map(Item::to_json).collect::<Vec<_>>(),
            "settled": self.settled, "cost_usd": self.cost_usd, "created": self.created, "updated": self.updated,
        })
    }

    pub fn from_json(v: &Value) -> Option<Chat> {
        Some(Chat {
            number: v["number"].as_u64()?,
            title: v["title"].as_str().unwrap_or("").to_string(),
            project: v["project"].as_str().unwrap_or("").to_string(),
            provider: v["provider"].as_str()?.to_string(),
            cwd: v["cwd"].as_str()?.to_string(),
            resume_id: v["provider_session_id"].as_str().map(String::from),
            settings: if v["settings"].is_object() { v["settings"].clone() } else { json!({}) },
            items: v["items"].as_array().into_iter().flatten().filter_map(Item::from_json).collect(),
            settled: v["settled"].as_bool().unwrap_or(false),
            cost_usd: v["cost_usd"].as_f64().unwrap_or(0.0),
            created: v["created"].as_u64().unwrap_or(0),
            updated: v["updated"].as_u64().unwrap_or(0),
        })
    }
}

const TITLE_CHARS: usize = 48;

/// A title from the first message: its first line, cut at a word.
pub fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line = line.trim_start_matches(['#', '-', '*', ' ']);
    if line.chars().count() <= TITLE_CHARS {
        return line.trim_end_matches(['.', ':', ',']).to_string();
    }
    let head: String = line.chars().take(TITLE_CHARS).collect();
    let cut = head.rfind(' ').filter(|at| *at > TITLE_CHARS / 2).unwrap_or(head.len());
    format!("{}…", head[..cut].trim_end_matches(['.', ':', ',', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_numbers_match() {
        assert_eq!(id_of(41), "WB-41");
        assert_eq!(number_of("WB-41"), Some(41));
        assert_eq!(number_of("41"), None);
    }

    #[test]
    fn title_is_the_first_line_cut_at_a_word() {
        assert_eq!(title_from("\n  Rows with commas are dropped.\nMore"), "Rows with commas are dropped");
        assert_eq!(
            title_from("Users want to export the filtered order list as a CSV file, see #4120"),
            "Users want to export the filtered order list as…"
        );
        assert_eq!(title_from("Длинноеоченьдлинноесловобезпробеловдлинноеоченьдлинноесловобез").chars().count(), 49);
        assert_eq!(title_from("  "), "");
    }

    #[test]
    fn a_chat_survives_saving() {
        let item = Item {
            id: 4120,
            kind: "Bug".into(),
            title: "T".into(),
            state: "New".into(),
            url: "https://x/1".into(),
            announced: true,
        };
        let chat = Chat {
            number: 7,
            title: "Retry".into(),
            project: "api".into(),
            provider: "claude".into(),
            cwd: "/src/api".into(),
            resume_id: Some("abc".into()),
            settings: json!({ "model": "opus" }),
            items: vec![item],
            settled: true,
            cost_usd: 0.5,
            created: 1,
            updated: 2,
        };
        assert_eq!(Chat::from_json(&chat.to_json()), Some(chat));
    }
}
