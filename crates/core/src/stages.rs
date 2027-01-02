//! Stages: the kinds of work done on a task (refinement, research, grilling,
//! ...). A stage is a name plus a prompt file; sending a message at a stage
//! sends that prompt, filled in with the chat and the user's message.
//!
//! The list lives in `<home>/config.json`, so stages can be added, renamed or
//! pointed at other files (for example a skill's Markdown file) without a new
//! build. Defaults are written on first run and never overwritten afterwards.

use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct Stage {
    pub id: String,
    /// `{"en": "...", "ru": "..."}`
    pub title: Value,
    /// Absolute, or relative to the data folder.
    pub prompt: PathBuf,
}

impl Stage {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "prompt": self.prompt.to_string_lossy() })
    }
}

macro_rules! default_stage {
    ($id:literal, $en:literal, $ru:literal) => {
        ($id, $en, $ru, include_str!(concat!("../../../stages/", $id, ".md")))
    };
}

/// id, English title, Russian title, prompt text shipped inside the program.
const DEFAULTS: &[(&str, &str, &str, &str)] = &[
    default_stage!("refinement", "Refinement", "Уточнение"),
    default_stage!("research", "Research", "Исследование"),
    default_stage!("understanding", "Understanding", "Понимание"),
    default_stage!("proposal", "Proposal", "Предложение"),
    default_stage!("grilling", "Grilling", "Grilling"),
];

/// Read the stage list, creating `config.json` and the default prompt files
/// when they do not exist yet.
pub fn load(home: &Path) -> io::Result<Vec<Stage>> {
    let config_path = home.join("config.json");
    if !config_path.exists() {
        fs::create_dir_all(home.join("stages"))?;
        let mut stages = Vec::new();
        for (id, en, ru, text) in DEFAULTS {
            let file = format!("stages/{id}.md");
            if !home.join(&file).exists() {
                fs::write(home.join(&file), text)?;
            }
            stages.push(json!({ "id": id, "title": { "en": en, "ru": ru }, "prompt": file }));
        }
        let config = json!({ "stages": stages });
        fs::write(&config_path, serde_json::to_string_pretty(&config).unwrap_or_default())?;
    }
    let text = fs::read_to_string(&config_path)?;
    let config: Value = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", config_path.display())))?;
    Ok(config["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let prompt = PathBuf::from(s["prompt"].as_str()?);
            Some(Stage {
                id: s["id"].as_str()?.to_string(),
                title: s["title"].clone(),
                prompt: if prompt.is_absolute() { prompt } else { home.join(prompt) },
            })
        })
        .collect())
}

/// What a prompt is filled in with.
pub struct Filling<'a> {
    /// The chat's id, e.g. `WB-41`.
    pub id: &'a str,
    pub title: &'a str,
    /// The user's message.
    pub message: &'a str,
    pub folder: &'a Path,
}

/// The stage's prompt filled in. Placeholders:
/// `{{task.id}}`, `{{task.title}}`, `{{task.description}}`, `{{task.folder}}`.
pub fn render(stage: &Stage, filling: &Filling) -> Result<String, String> {
    let template = fs::read_to_string(&stage.prompt)
        .map_err(|e| format!("cannot read the prompt file {}: {e}", stage.prompt.display()))?;
    Ok(fill(&template, filling))
}

/// The message goes in last, so placeholders inside it stay as typed.
fn fill(template: &str, filling: &Filling) -> String {
    template
        .replace("{{task.id}}", filling.id)
        .replace("{{task.title}}", filling.title)
        .replace("{{task.folder}}", &filling.folder.to_string_lossy())
        .replace("{{task.description}}", filling.message.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_and_the_message_is_not_reinterpreted() {
        let filling = Filling {
            id: "WB-1",
            title: "Retry on timeout",
            message: "Mentions {{task.id}} literally",
            folder: Path::new("/data/t"),
        };
        let text = fill("# {{task.id}} {{task.title}}\n{{task.description}}\nFiles: {{task.folder}}", &filling);
        assert_eq!(text, "# WB-1 Retry on timeout\nMentions {{task.id}} literally\nFiles: /data/t");
    }

    #[test]
    fn every_default_prompt_uses_the_task() {
        for (id, _, _, text) in DEFAULTS {
            assert!(text.contains("{{task.title}}") && text.contains("{{task.description}}"), "{id}");
        }
    }
}
