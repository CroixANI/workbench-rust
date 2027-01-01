use serde_json::{json, Value};

/// A folder on disk (usually a repository) that sessions work in.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// Readable and stable; also the name of the project's data folder.
    pub id: String,
    pub name: String,
    pub path: String,
}

impl Project {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "path": self.path })
    }

    pub fn from_json(v: &Value) -> Option<Project> {
        Some(Project {
            id: v["id"].as_str()?.to_string(),
            name: v["name"].as_str()?.to_string(),
            path: v["path"].as_str()?.to_string(),
        })
    }

    /// A new project for a folder, with an id no other project uses.
    pub fn for_folder(path: &str, taken: impl Fn(&str) -> bool) -> Project {
        let path = trim_path(path);
        let name = path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("project").to_string();
        let base = slug(&name);
        let mut id = base.clone();
        let mut n = 2;
        while taken(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        Project { id, name, path: path.to_string() }
    }
}

/// The same folder written with or without a trailing separator is one project.
pub fn trim_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        path
    } else {
        trimmed
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "project".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_readable_and_unique() {
        let first = Project::for_folder("/work/My Repo.Web/", |_| false);
        assert_eq!(
            (first.id.as_str(), first.name.as_str(), first.path.as_str()),
            ("my-repo-web", "My Repo.Web", "/work/My Repo.Web")
        );
        let second = Project::for_folder(r"C:\src\my-repo-web", |id| id == "my-repo-web");
        assert_eq!(second.id, "my-repo-web-2");
        assert_eq!(Project::for_folder("/тест", |_| false).id, "project");
    }
}
