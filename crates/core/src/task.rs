use serde_json::{json, Value};

/// A piece of engineering work being prepared for delivery: the thing every
/// discussion belongs to. Its folder on disk holds everything known about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// Unique within its project. `local-3` for tasks typed in by hand; tasks
    /// imported from a tracker will carry the tracker's own number.
    pub id: String,
    pub project: String,
    pub title: String,
    /// The task as originally stated.
    pub description: String,
    /// Where the task came from, e.g. `{"kind": "local"}`.
    pub source: Value,
    pub created: u64,
    pub updated: u64,
}

impl Task {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "project": self.project, "title": self.title, "description": self.description,
            "source": self.source, "created": self.created, "updated": self.updated,
        })
    }

    pub fn from_json(v: &Value) -> Option<Task> {
        Some(Task {
            id: v["id"].as_str()?.to_string(),
            project: v["project"].as_str()?.to_string(),
            title: v["title"].as_str().unwrap_or("").to_string(),
            description: v["description"].as_str().unwrap_or("").to_string(),
            source: v["source"].clone(),
            created: v["created"].as_u64().unwrap_or(0),
            updated: v["updated"].as_u64().unwrap_or(0),
        })
    }
}

/// The id for the next hand-made task, given the ids already used in the project.
pub fn next_local_id<'a>(existing: impl Iterator<Item = &'a str>) -> String {
    let highest = existing.filter_map(|id| id.strip_prefix("local-")?.parse::<u64>().ok()).max().unwrap_or(0);
    format!("local-{}", highest + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_ids_count_up_and_ignore_tracker_ids() {
        assert_eq!(next_local_id(std::iter::empty()), "local-1");
        assert_eq!(next_local_id(["local-2", "165853", "local-7"].into_iter()), "local-8");
    }
}
