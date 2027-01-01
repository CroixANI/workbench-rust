//! Everything on disk. The layout is meant to be read by people and by other
//! tools (an agent can be pointed at a task's folder):
//!
//!   <root>/projects/<project>/project.json
//!   <root>/projects/<project>/tasks/<task>/task.json
//!   <root>/projects/<project>/tasks/<task>/discussions/<session>/session.json
//!   <root>/projects/<project>/tasks/<task>/discussions/<session>/transcript.jsonl
//!
//! A task owns its folder: decisions, the agreed statement and usage reports
//! will be more files next to `task.json`. The rest of the core only uses the
//! methods below, so a different storage stays inside this file.

use crate::project::Project;
use crate::session::SessionMeta;
use crate::task::Task;
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

/// A session saved by an earlier layout, with the files it consists of.
pub struct Orphan {
    pub meta: SessionMeta,
    meta_file: PathBuf,
    transcript_file: PathBuf,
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
        Ok(Store { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn project_dir(&self, project: &str) -> PathBuf {
        self.root.join("projects").join(project)
    }

    /// The folder that belongs to one task.
    pub fn task_dir(&self, project: &str, task: &str) -> PathBuf {
        self.project_dir(project).join("tasks").join(task)
    }

    fn session_dir(&self, meta: &SessionMeta) -> PathBuf {
        self.task_dir(&meta.project, &meta.task).join("discussions").join(&meta.id)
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

    pub fn tasks(&self, project: &str) -> Vec<Task> {
        subfolders(&self.project_dir(project).join("tasks"))
            .iter()
            .filter_map(|dir| Task::from_json(&read_json(&dir.join("task.json"))?))
            .collect()
    }

    pub fn save_task(&self, task: &Task) -> io::Result<()> {
        let dir = self.task_dir(&task.project, &task.id);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("task.json"), task.to_json().to_string())
    }

    pub fn sessions(&self, task: &Task) -> Vec<SessionMeta> {
        subfolders(&self.task_dir(&task.project, &task.id).join("discussions"))
            .iter()
            .filter_map(|dir| SessionMeta::from_json(&read_json(&dir.join("session.json"))?))
            .collect()
    }

    pub fn save_session(&self, meta: &SessionMeta) -> io::Result<()> {
        let dir = self.session_dir(meta);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("session.json"), meta.to_json().to_string())
    }

    pub fn append(&self, meta: &SessionMeta, line: &str) -> io::Result<()> {
        let path = self.session_dir(meta).join("transcript.jsonl");
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(file, "{line}")
    }

    pub fn transcript(&self, meta: &SessionMeta) -> Vec<Value> {
        fs::read_to_string(self.session_dir(meta).join("transcript.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// How many events the transcript holds: the `seq` of the next one.
    pub fn transcript_len(&self, meta: &SessionMeta) -> u64 {
        fs::read_to_string(self.session_dir(meta).join("transcript.jsonl"))
            .map(|text| text.lines().count() as u64)
            .unwrap_or(0)
    }

    /// Sessions saved before tasks existed: flat files in `<root>/sessions`
    /// (first prototype) or folders in `projects/<project>/sessions` (second).
    pub fn orphans(&self) -> Vec<Orphan> {
        let mut found = Vec::new();
        let flat = self.root.join("sessions");
        for path in fs::read_dir(&flat).into_iter().flatten().flatten().map(|e| e.path()) {
            let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".meta.json")) else {
                continue;
            };
            if let Some(meta) = read_json(&path).and_then(|json| SessionMeta::from_json(&json)) {
                found.push(Orphan { meta, transcript_file: flat.join(format!("{id}.jsonl")), meta_file: path });
            }
        }
        for project in subfolders(&self.root.join("projects")) {
            for dir in subfolders(&project.join("sessions")) {
                if let Some(meta) = read_json(&dir.join("session.json")).and_then(|json| SessionMeta::from_json(&json))
                {
                    found.push(Orphan {
                        meta,
                        meta_file: dir.join("session.json"),
                        transcript_file: dir.join("transcript.jsonl"),
                    });
                }
            }
        }
        found
    }

    /// Move an orphan under its task. `orphan.meta` must name a project and a task.
    /// The old folders are tidied up too, which only succeeds once they are empty.
    pub fn adopt(&self, orphan: &Orphan) -> io::Result<()> {
        self.save_session(&orphan.meta)?;
        if orphan.transcript_file.exists() {
            fs::rename(&orphan.transcript_file, self.session_dir(&orphan.meta).join("transcript.jsonl"))?;
        }
        fs::remove_file(&orphan.meta_file)?;
        for dir in orphan.meta_file.ancestors().skip(1).take(2) {
            let _ = fs::remove_dir(dir);
        }
        Ok(())
    }
}
