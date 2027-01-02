//! Everything on disk. The layout is meant to be read by people and by other
//! tools (an assistant is pointed at a chat's folder):
//!
//!   <root>/projects/<project>/project.json
//!   <root>/chats/counter                    the highest chat number ever given out
//!   <root>/chats/WB-41/chat.json
//!   <root>/chats/WB-41/transcript.jsonl
//!   <root>/chats/WB-41/items/4120.md        an attached work item, as text
//!
//! A chat owns its folder: the assistant's notes and results are more files
//! next to `chat.json`. The rest of the core only uses the methods below, so a
//! different storage stays inside this file.

use crate::chat::{id_of, Chat};
use crate::project::Project;
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

/// A discussion saved by the earlier layout (project → task → discussions).
pub struct OldDiscussion {
    pub task: Value,
    pub session: Value,
    dir: PathBuf,
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

impl Store {
    pub fn open(root: PathBuf) -> io::Result<Store> {
        fs::create_dir_all(root.join("projects"))?;
        fs::create_dir_all(root.join("chats"))?;
        Ok(Store { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn project_dir(&self, project: &str) -> PathBuf {
        self.root.join("projects").join(project)
    }

    /// The folder that belongs to one chat.
    pub fn chat_dir(&self, number: u64) -> PathBuf {
        self.root.join("chats").join(id_of(number))
    }

    pub fn projects(&self) -> Vec<Project> {
        subfolders(&self.root.join("projects"))
            .iter()
            .filter_map(|dir| Project::from_json(&read_json(&dir.join("project.json"))?))
            .collect()
    }

    pub fn save_project(&self, project: &Project) -> io::Result<()> {
        let dir = self.project_dir(&project.id);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("project.json"), project.to_json().to_string())
    }

    pub fn chats(&self) -> Vec<Chat> {
        subfolders(&self.root.join("chats"))
            .iter()
            .filter_map(|dir| Chat::from_json(&read_json(&dir.join("chat.json"))?))
            .collect()
    }

    pub fn save_chat(&self, chat: &Chat) -> io::Result<()> {
        let dir = self.chat_dir(chat.number);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("chat.json"), chat.to_json().to_string())
    }

    /// Delete a chat's folder with everything in it.
    pub fn remove_chat(&self, number: u64) -> io::Result<()> {
        fs::remove_dir_all(self.chat_dir(number))
    }

    /// The highest chat number ever given out, so a removed chat's number is not used again.
    pub fn counter(&self) -> u64 {
        fs::read_to_string(self.root.join("chats").join("counter"))
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0)
    }

    pub fn save_counter(&self, number: u64) -> io::Result<()> {
        fs::write(self.root.join("chats").join("counter"), number.to_string())
    }

    /// Keep an attached work item as a file the assistant can read. Returns its path.
    pub fn save_item(&self, number: u64, item: u64, text: &str) -> io::Result<PathBuf> {
        let dir = self.chat_dir(number).join("items");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{item}.md"));
        fs::write(&path, text)?;
        Ok(path)
    }

    pub fn item_path(&self, number: u64, item: u64) -> PathBuf {
        self.chat_dir(number).join("items").join(format!("{item}.md"))
    }

    pub fn append(&self, number: u64, line: &str) -> io::Result<()> {
        let path = self.chat_dir(number).join("transcript.jsonl");
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(file, "{line}")
    }

    pub fn transcript(&self, number: u64) -> Vec<Value> {
        fs::read_to_string(self.chat_dir(number).join("transcript.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// How many events the transcript holds: the `seq` of the next one.
    pub fn transcript_len(&self, number: u64) -> u64 {
        fs::read_to_string(self.chat_dir(number).join("transcript.jsonl"))
            .map(|text| text.lines().count() as u64)
            .unwrap_or(0)
    }

    /// Discussions saved when a task had several of them, oldest first.
    pub fn old_discussions(&self) -> Vec<OldDiscussion> {
        let mut found = Vec::new();
        for project in subfolders(&self.root.join("projects")) {
            for task_dir in subfolders(&project.join("tasks")) {
                let Some(task) = read_json(&task_dir.join("task.json")) else { continue };
                for dir in subfolders(&task_dir.join("discussions")) {
                    if let Some(session) = read_json(&dir.join("session.json")) {
                        found.push(OldDiscussion { task: task.clone(), session, dir });
                    }
                }
            }
        }
        found.sort_by_key(|d| d.session["created"].as_u64().unwrap_or(0));
        found
    }

    /// Move an old discussion's transcript into the chat made from it. The
    /// task's own folder stays where it was, with whatever else is in it.
    pub fn adopt(&self, old: &OldDiscussion, chat: &Chat) -> io::Result<()> {
        self.save_chat(chat)?;
        let transcript = old.dir.join("transcript.jsonl");
        if transcript.exists() {
            fs::rename(transcript, self.chat_dir(chat.number).join("transcript.jsonl"))?;
        }
        fs::remove_file(old.dir.join("session.json"))?;
        let _ = fs::remove_dir(&old.dir);
        Ok(())
    }
}
