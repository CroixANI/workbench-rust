//! Work items and chats: the tracker's settings, search, attaching and detaching.
//! Everything here that talks to the tracker runs `az` and takes seconds.

use super::Hub;
use crate::azure::{self, AzureConfig, WorkItem};
use crate::chat::{Chat, Item};
use crate::config;
use crate::event::Event;
use crate::mentions;
use serde_json::{json, Value};
use std::sync::Arc;

const SHORTEST_SEARCH: usize = 2;

impl Hub {
    /// The Azure DevOps connection.
    pub fn tracker(&self) -> Value {
        let azure = self.azure.lock().unwrap().clone();
        let mut json = azure.to_json();
        json["configured"] = json!(azure.is_set());
        json
    }

    /// Save the Azure DevOps connection (`{organization, project}`) to `config.json`.
    pub fn set_tracker(&self, settings: &Value) -> Result<Value, String> {
        let azure = AzureConfig::from_json(settings);
        azure.validate()?;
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

    /// Work items whose title contains the text, or whose number it is.
    pub fn search_items(&self, text: &str) -> Result<Vec<WorkItem>, String> {
        let text = text.trim();
        if text.chars().count() < SHORTEST_SEARCH {
            return Err("type at least two characters".into());
        }
        azure::search(&self.tracker_config()?, text)
    }

    /// Attach a work item to a chat, as the item is right now: its text is
    /// saved in the chat's folder and the assistant hears about it with the
    /// next message. Attaching it again refreshes it.
    pub fn attach(&self, id: &str, item: u64) -> Result<Chat, String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        let found = azure::show(&self.tracker_config()?, item)?;
        self.store
            .save_item(chat.number, found.id, &found.to_markdown())
            .map_err(|e| format!("cannot save the work item: {e}"))?;
        self.update(id, |chat| {
            let announced = chat.items.iter().any(|i| i.id == found.id && i.announced);
            chat.items.retain(|i| i.id != found.id);
            chat.items.push(Item {
                id: found.id,
                kind: found.kind.clone(),
                title: found.title.clone(),
                state: found.state.clone(),
                url: found.url.clone(),
                announced,
            });
        });
        self.chat(id).ok_or_else(|| "no such chat".to_string())
    }

    /// Take a work item off a chat. The item itself is not touched.
    pub fn detach(&self, id: &str, item: u64) -> Result<Chat, String> {
        let chat = self.chat(id).ok_or("no such chat")?;
        let _ = std::fs::remove_file(self.store.item_path(chat.number, item));
        self.update(id, |chat| chat.items.retain(|i| i.id != item));
        self.chat(id).ok_or_else(|| "no such chat".to_string())
    }

    /// Before the first message goes out: attach the items picked on the "new
    /// chat" screen and the ones the message links to. A failure is shown in
    /// the chat and does not stop the message.
    pub(super) fn attach_before_first_message(self: &Arc<Self>, id: &str, picked: &[u64], text: &str) {
        let mut wanted: Vec<u64> = picked.to_vec();
        for mention in self.mentioned(text).into_iter().filter(|m| m.explicit) {
            if !wanted.contains(&mention.id) {
                wanted.push(mention.id);
            }
        }
        for item in wanted {
            if let Err(e) = self.attach(id, item) {
                self.emit(id, Event::Error { text: format!("Work item {item} was not attached: {e}") });
            }
        }
    }

    /// Offer the items the message names by bare number (`#4120`). Numbers
    /// that are not work items are passed over silently: it was only a guess.
    pub(super) fn suggest_mentioned(&self, id: &str, text: &str) {
        let Ok(azure) = self.tracker_config() else { return };
        let attached: Vec<u64> = self.chat(id).map(|c| c.items.iter().map(|i| i.id).collect()).unwrap_or_default();
        for mention in self.mentioned(text) {
            if mention.explicit || attached.contains(&mention.id) {
                continue;
            }
            if let Ok(found) = azure::show(&azure, mention.id) {
                let item = json!({
                    "id": found.id, "kind": found.kind, "title": found.title, "state": found.state, "url": found.url,
                });
                self.emit(id, Event::Suggestion { item });
            }
        }
    }

    fn mentioned(&self, text: &str) -> Vec<mentions::Mention> {
        match self.tracker_config() {
            Ok(azure) => mentions::find(text, &azure.organization),
            Err(_) => Vec::new(),
        }
    }
}
