use super::*;
use crate::provider::{OptionChoice, OptionSpec};
use crate::util::random_hex;
use std::fs;
use std::time::{Duration, Instant};

/// An assistant that repeats what it was sent.
struct Echo(Sink);

impl Provider for Echo {
    fn send(&mut self, text: &str) -> Result<(), String> {
        self.0.emit(Event::Assistant { text: format!("got: {text}") });
        self.0.emit(Event::Status { running: false });
        Ok(())
    }

    fn respond(&mut self, _request_id: &str, _answer: &Answer) -> Result<(), String> {
        Ok(())
    }

    fn interrupt(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn echo() -> Vec<ProviderSpec> {
    let model =
        OptionSpec { id: "model", label: "Model", choices: vec![OptionChoice { value: "small", label: "Small" }] };
    vec![ProviderSpec { name: "echo", options: vec![model], build: Box::new(|sink| Box::new(Echo(sink))) }]
}

fn home() -> PathBuf {
    let home = std::env::temp_dir().join(format!("workbench-hub-{}", random_hex(1)));
    fs::create_dir_all(home.join("repo")).unwrap();
    home
}

fn new_chat(home: &Path, text: &str, stage: &str) -> NewChat {
    NewChat {
        provider: "echo".into(),
        folder: home.join("repo").to_string_lossy().into_owned(),
        settings: json!({ "model": "small" }),
        text: text.into(),
        stage: stage.into(),
        items: Vec::new(),
    }
}

/// The first message goes out in the background: wait for the answer.
fn answers(hub: &Hub, id: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let events = hub.history(id).unwrap().events;
        let count = events.iter().filter(|e| e["type"] == "assistant").count();
        if count >= wanted || Instant::now() > deadline {
            return events;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_chat_starts_with_a_number_a_folder_and_a_title_from_its_first_message() {
    let home = home();
    let hub = Hub::open(home.clone(), echo()).unwrap();
    assert_eq!(hub.next_number(), 1);
    let chat = hub.start(new_chat(&home, "Rows with commas are dropped from the export.", "")).unwrap();
    assert_eq!((chat.id().as_str(), chat.title.as_str()), ("WB-1", "Rows with commas are dropped from the export"));
    assert_eq!(chat.project, "repo");
    let events = answers(&hub, "WB-1", 1);
    assert_eq!(events[0]["type"], "user");
    assert_eq!(events[0]["sent"], Value::Null);
    assert_eq!(events[1]["text"], "got: Rows with commas are dropped from the export.");
    assert!(home.join("chats/WB-1/.workbench/chat.json").exists());
    assert!(home.join("chats/WB-1/.workbench/transcript.jsonl").exists());
    let beside_the_work: Vec<_> =
        fs::read_dir(home.join("chats/WB-1")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(beside_the_work, [".workbench"]);
    assert!(hub.start(new_chat(&home, "  ", "")).is_err());
    assert!(hub.start(NewChat { settings: json!({ "model": "huge" }), ..new_chat(&home, "x", "") }).is_err());
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_stage_prompt_wraps_the_message_and_the_chat_shows_what_was_sent() {
    let home = home();
    let hub = Hub::open(home.clone(), echo()).unwrap();
    hub.start(new_chat(&home, "Retry uploads after a timeout", "grilling")).unwrap();
    let events = answers(&hub, "WB-1", 1);
    assert_eq!(events[0]["text"], "Retry uploads after a timeout");
    let sent = events[0]["sent"].as_str().unwrap();
    assert!(sent.contains("## Task WB-1: Retry uploads after a timeout") && sent.contains("grilling"));
    assert!(sent.contains(&home.join("chats/WB-1").to_string_lossy().into_owned()));
    assert!(hub.send("WB-1", "next", "nope").is_err());
    hub.send("WB-1", "next", "").unwrap();
    assert_eq!(answers(&hub, "WB-1", 2)[3]["text"], "got: next");
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn settling_hides_and_removing_deletes_the_folder_but_not_the_number() {
    let home = home();
    let hub = Hub::open(home.clone(), echo()).unwrap();
    hub.start(new_chat(&home, "first", "")).unwrap();
    answers(&hub, "WB-1", 1);
    assert!(hub.settle("WB-1", true).unwrap().settled);
    assert_eq!(hub.rename("WB-1", " Better name ").unwrap().title, "Better name");
    assert!(hub.rename("WB-1", " ").is_err());
    hub.remove("WB-1").unwrap();
    assert!(!home.join("chats/WB-1").exists());
    assert!(hub.chat("WB-1").is_none() && hub.remove("WB-1").is_err());
    drop(hub);
    let reopened = Hub::open(home.clone(), echo()).unwrap();
    assert_eq!(reopened.start(new_chat(&home, "second", "")).unwrap().id(), "WB-2");
    answers(&reopened, "WB-2", 1);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn attached_items_are_announced_once_with_the_next_message() {
    let home = home();
    let hub = Hub::open(home.clone(), echo()).unwrap();
    hub.start(new_chat(&home, "first", "")).unwrap();
    answers(&hub, "WB-1", 1);
    let item = Item {
        id: 4120,
        kind: "Bug".into(),
        title: "Commas".into(),
        state: "New".into(),
        url: String::new(),
        announced: false,
    };
    hub.update("WB-1", |chat| chat.items.push(item));
    hub.send("WB-1", "look at it", "").unwrap();
    let events = answers(&hub, "WB-1", 2);
    let sent = events[2]["sent"].as_str().unwrap();
    assert!(sent.starts_with("look at it\n\nWork items attached to this chat"));
    assert!(sent.contains("- Bug 4120 \"Commas\": ") && sent.contains("4120.md"));
    hub.send("WB-1", "again", "").unwrap();
    assert_eq!(answers(&hub, "WB-1", 3)[4]["sent"], Value::Null);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn discussions_of_the_earlier_layout_become_chats() {
    let home = home();
    let task_dir = home.join("projects/repo/tasks/4120");
    let old = task_dir.join("discussions/abc");
    fs::create_dir_all(&old).unwrap();
    let repo = home.join("repo").to_string_lossy().into_owned();
    fs::write(
        home.join("projects/repo/project.json"),
        json!({ "id": "repo", "name": "repo", "path": repo }).to_string(),
    )
    .unwrap();
    let source = json!({ "kind": "azure", "id": 4120, "type": "Bug", "state": "New", "url": "https://x/4120" });
    let task = json!({ "id": "4120", "project": "repo", "title": "Commas", "source": source });
    fs::write(task_dir.join("task.json"), task.to_string()).unwrap();
    let session = json!({ "id": "abc", "provider": "echo", "cwd": repo, "provider_session_id": "r1", "created": 5 });
    fs::write(old.join("session.json"), session.to_string()).unwrap();
    fs::write(old.join("transcript.jsonl"), "{\"type\":\"user\",\"text\":\"hi\"}\n").unwrap();

    let hub = Hub::open(home.clone(), echo()).unwrap();
    let chat = hub.chat("WB-1").unwrap();
    assert_eq!((chat.title.as_str(), chat.project.as_str(), chat.resume_id.as_deref()), ("Commas", "repo", Some("r1")));
    assert_eq!((chat.items[0].id, chat.items[0].announced), (4120, true));
    assert_eq!(hub.history("WB-1").unwrap().events[0]["text"], "hi");
    assert!(!old.exists() && task_dir.join("task.json").exists());
    drop(hub);
    assert_eq!(Hub::open(home.clone(), echo()).unwrap().chats().len(), 1);
    fs::remove_dir_all(home).unwrap();
}
