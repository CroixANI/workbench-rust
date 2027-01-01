//! Azure DevOps as the place tasks come from.
//!
//! Work items are read with the official `az` CLI (`az boards ...`), started as
//! a child process: the program never sees a password or a token, `az login` is
//! the user's own business. Turning the CLI's JSON into `WorkItem`s is done by
//! pure functions (`parse_list`, `parse_item`, `html_to_text`).
//!
//! Settings live under `"azure"` in `config.json`:
//!   organization   https://dev.azure.com/<name>
//!   project        the project's name
//!   query          WIQL for the list; empty means `default_query`

use crate::process;
use serde_json::{json, Value};

const ENV_KEY: &str = "WORKBENCH_AZ_BIN";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AzureConfig {
    pub organization: String,
    pub project: String,
    pub query: String,
}

impl AzureConfig {
    pub fn from_json(v: &Value) -> AzureConfig {
        let text = |key: &str| v[key].as_str().unwrap_or("").trim().to_string();
        AzureConfig {
            organization: text("organization").trim_end_matches('/').to_string(),
            project: text("project"),
            query: text("query"),
        }
    }

    /// What is saved in `config.json`.
    pub fn to_json(&self) -> Value {
        json!({ "organization": self.organization, "project": self.project, "query": self.query })
    }

    pub fn is_set(&self) -> bool {
        !self.organization.is_empty() && !self.project.is_empty()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.organization.starts_with("https://") {
            return Err("the organization must be an address like https://dev.azure.com/name".into());
        }
        if self.project.is_empty() {
            return Err("the project name is empty".into());
        }
        Ok(())
    }

    /// The WIQL that will be run: the user's own, or the default for the project.
    pub fn effective_query(&self) -> String {
        if self.query.is_empty() {
            default_query(&self.project)
        } else {
            self.query.clone()
        }
    }

    /// The page of a work item in the browser.
    pub fn web_url(&self, id: u64) -> String {
        format!("{}/{}/_workitems/edit/{id}", self.organization, encode_path(&self.project))
    }
}

/// Open work assigned to the signed-in user, most recently changed first.
/// The project is written out: `az` does not fill in the `@project` macro.
pub fn default_query(project: &str) -> String {
    format!(
        "select [System.Id], [System.WorkItemType], [System.Title], [System.State], [System.AssignedTo], \
         [System.Description] from WorkItems where [System.TeamProject] = '{}' and [System.AssignedTo] = @Me \
         and [System.State] not in ('Closed', 'Done', 'Removed') order by [System.ChangedDate] desc",
        project.replace('\'', "''")
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkItem {
    pub id: u64,
    /// Task, Feature, Product Backlog Item, User Story, Bug, ...
    pub kind: String,
    pub title: String,
    pub state: String,
    /// Display name only.
    pub assigned: String,
    /// Plain text or Markdown; HTML from the tracker is converted, never kept.
    pub description: String,
    pub rev: u64,
    pub url: String,
}

impl WorkItem {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "kind": self.kind, "title": self.title, "state": self.state,
            "assigned": self.assigned, "description": self.description, "rev": self.rev, "url": self.url,
        })
    }

    /// What a task remembers about where it came from.
    pub fn source(&self, config: &AzureConfig) -> Value {
        json!({
            "kind": "azure", "organization": config.organization, "project": config.project,
            "id": self.id, "type": self.kind, "state": self.state, "rev": self.rev, "url": self.url,
        })
    }
}

/// The work items the configured query returns.
pub fn list(config: &AzureConfig) -> Result<Vec<WorkItem>, String> {
    let wiql = config.effective_query();
    let out = az(&["boards", "query", "--org", &config.organization, "--wiql", &wiql])?;
    // An empty result is printed as nothing at all.
    if out.trim().is_empty() {
        return Ok(Vec::new());
    }
    let parsed: Value = serde_json::from_str(&out).map_err(|e| format!("az printed something that is not JSON: {e}"))?;
    Ok(parse_list(&parsed, config))
}

/// One work item with all its fields, as it is right now.
pub fn show(config: &AzureConfig, id: u64) -> Result<WorkItem, String> {
    let out = az(&["boards", "work-item", "show", "--org", &config.organization, "--id", &id.to_string()])?;
    let parsed: Value = serde_json::from_str(&out).map_err(|e| format!("az printed something that is not JSON: {e}"))?;
    parse_item(&parsed, config).ok_or_else(|| format!("work item {id} came back without an id"))
}

fn az(args: &[&str]) -> Result<String, String> {
    let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    all.extend(["--only-show-errors", "-o", "json"].map(String::from));
    process::run_once(ENV_KEY, "az", &all)
}

pub fn parse_list(v: &Value, config: &AzureConfig) -> Vec<WorkItem> {
    v.as_array().into_iter().flatten().filter_map(|item| parse_item(item, config)).collect()
}

pub fn parse_item(v: &Value, config: &AzureConfig) -> Option<WorkItem> {
    let fields = &v["fields"];
    let id = v["id"].as_u64().or_else(|| fields["System.Id"].as_u64())?;
    let text = |key: &str| fields[key].as_str().unwrap_or("").trim().to_string();
    // Newer organizations may keep long fields as Markdown instead of HTML.
    let long = |key: &str| {
        let raw = fields[key].as_str().unwrap_or("");
        let markdown = v["multilineFieldsFormat"][key].as_str().is_some_and(|f| f.eq_ignore_ascii_case("markdown"));
        if markdown { raw.trim().to_string() } else { html_to_text(raw) }
    };
    let mut description = long("System.Description");
    for (key, heading) in [
        ("Microsoft.VSTS.TCM.ReproSteps", "Repro steps"),
        ("Microsoft.VSTS.Common.AcceptanceCriteria", "Acceptance criteria"),
    ] {
        let part = long(key);
        if !part.is_empty() {
            if !description.is_empty() {
                description.push_str("\n\n");
            }
            description.push_str(&format!("## {heading}\n\n{part}"));
        }
    }
    Some(WorkItem {
        id,
        kind: text("System.WorkItemType"),
        title: text("System.Title"),
        state: text("System.State"),
        assigned: fields["System.AssignedTo"]["displayName"].as_str().unwrap_or("").to_string(),
        description,
        rev: v["rev"].as_u64().or_else(|| fields["System.Rev"].as_u64()).unwrap_or(0),
        url: config.web_url(id),
    })
}

fn encode_path(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Readable text from the HTML a tracker keeps in its long fields: headings,
/// lists, paragraphs and links survive as Markdown-like text, everything else
/// (styles, scripts, attributes) is dropped. The result is only ever shown as text.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    // One entry per open list: `Some(n)` is the next number of an ordered list.
    let mut lists: Vec<Option<u32>> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        push_text(&mut out, &rest[..start]);
        // `2 < 3` is text, not the start of a tag.
        if !rest[start + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            out.push('<');
            rest = &rest[start + 1..];
            continue;
        }
        let Some(len) = rest[start..].find('>') else {
            rest = &rest[start..];
            break;
        };
        let tag = &rest[start + 1..start + len];
        rest = &rest[start + len + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let name = name.to_ascii_lowercase();
        match (name.as_str(), closing) {
            ("script" | "style", false) => {
                // Skip to the matching end tag: its content is never text.
                let end = format!("</{name}");
                let lower = rest.to_ascii_lowercase();
                rest = match lower.find(&end) {
                    Some(at) => rest[at..].split_once('>').map(|(_, after)| after).unwrap_or(""),
                    None => "",
                };
            }
            ("br", _) => out.push('\n'),
            ("p" | "div" | "tr" | "table" | "blockquote" | "pre", _) => block(&mut out, 1),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                block(&mut out, 2);
                out.push_str("## ");
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => block(&mut out, 2),
            ("ol" | "ul", false) => {
                if lists.is_empty() {
                    block(&mut out, 2);
                }
                lists.push((name == "ol").then_some(1));
            }
            ("ol" | "ul", true) => {
                lists.pop();
                block(&mut out, if lists.is_empty() { 2 } else { 1 });
            }
            ("li", false) => {
                block(&mut out, 1);
                out.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                match lists.last_mut() {
                    Some(Some(n)) => {
                        out.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => out.push_str("- "),
                }
            }
            ("td" | "th", true) => out.push('\t'),
            ("a", false) => links.push(attribute(tag, "href").unwrap_or_default()),
            ("a", true) => {
                if let Some(href) = links.pop().filter(|h| h.starts_with("http") && !out.ends_with(h.as_str())) {
                    out.push_str(&format!(" ({href})"));
                }
            }
            _ => {}
        }
    }
    push_text(&mut out, rest);
    tidy(&out)
}

/// Make sure the text ends with `newlines` line breaks (nothing at the very start).
fn block(out: &mut String, newlines: usize) {
    let kept = out.trim_end_matches([' ', '\t']).len();
    out.truncate(kept);
    if out.is_empty() {
        return;
    }
    let have = out.chars().rev().take_while(|c| *c == '\n').count();
    out.push_str(&"\n".repeat(newlines.saturating_sub(have)));
}

fn push_text(out: &mut String, raw: &str) {
    let text = decode_entities(raw);
    // Line breaks in HTML source are just spaces.
    let mut last_space = out.is_empty() || out.ends_with([' ', '\n']);
    for c in text.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c == ' ' && last_space {
            continue;
        }
        last_space = c == ' ';
        out.push(c);
    }
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let value = &tag[at..];
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let end = value[1..].find(quote)?;
    Some(decode_entities(&value[1..1 + end]))
}

fn decode_entities(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(at, _)| at);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            Some(match name {
                "nbsp" => ' ',
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            })
        });
        match (decoded, end) {
            (Some(c), Some(end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// No trailing spaces, no more than one empty line in a row, no empty edges.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut empty = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            empty += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if empty > 0 { "\n\n" } else { "\n" });
        }
        empty = 0;
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AzureConfig {
        AzureConfig {
            organization: "https://dev.azure.com/example".into(),
            project: "Scheduling Assistant".into(),
            query: String::new(),
        }
    }

    // The shape `az boards query -o json` prints (azure-cli 2.90), people renamed.
    const QUERY_OUTPUT: &str = r#"[
      {"fields": {
         "System.AssignedTo": {"descriptor": "msa.abc", "displayName": "Alex Example", "id": "0846af71",
                               "uniqueName": "alex@example.com", "url": "https://vssps.example/identities/0846af71"},
         "System.Description": "<div><ol><li>Ensure that `User` class has all required fields (except Roles)</li><li>And create Migration to create table in database</li><li>Check that migration works by applying it</li></ol></div>",
         "System.Id": 53, "System.State": "New", "System.Title": "T: [BE] Add User entity", "System.WorkItemType": "Task"},
       "id": 53, "multilineFieldsFormat": {}, "relations": null, "rev": 8,
       "url": "https://example.visualstudio.com/_apis/wit/workItems/53"},
      {"fields": {"System.Id": 41, "System.State": "New", "System.Title": "Users", "System.WorkItemType": "User Story"},
       "id": 41, "multilineFieldsFormat": {}, "relations": null, "rev": 3,
       "url": "https://example.visualstudio.com/_apis/wit/workItems/41"}
    ]"#;

    #[test]
    fn query_output_becomes_work_items() {
        let items = parse_list(&serde_json::from_str(QUERY_OUTPUT).unwrap(), &config());
        assert_eq!(items.len(), 2);
        let first = &items[0];
        assert_eq!((first.id, first.kind.as_str(), first.state.as_str(), first.rev), (53, "Task", "New", 8));
        assert_eq!(first.title, "T: [BE] Add User entity");
        assert_eq!(first.assigned, "Alex Example");
        assert_eq!(
            first.description,
            "1. Ensure that `User` class has all required fields (except Roles)\n\
             2. And create Migration to create table in database\n\
             3. Check that migration works by applying it"
        );
        assert_eq!(first.url, "https://dev.azure.com/example/Scheduling%20Assistant/_workitems/edit/53");
        // Unassigned, no description.
        assert_eq!((items[1].assigned.as_str(), items[1].description.as_str()), ("", ""));
    }

    #[test]
    fn source_names_the_tracker_and_the_item_without_personal_data() {
        let items = parse_list(&serde_json::from_str(QUERY_OUTPUT).unwrap(), &config());
        let source = items[0].source(&config());
        assert_eq!(source["kind"], "azure");
        assert_eq!(source["id"], 53);
        assert_eq!(source["type"], "Task");
        assert!(!source.to_string().contains("example.com"));
    }

    #[test]
    fn acceptance_criteria_follow_the_description_and_markdown_is_kept() {
        let item: Value = serde_json::from_str(
            r##"{"id": 7, "rev": 2, "multilineFieldsFormat": {"System.Description": "Markdown"},
                "fields": {"System.Title": "Export", "System.WorkItemType": "Product Backlog Item", "System.State": "Approved",
                           "System.Description": "# Goal\n\n<b>kept as typed</b>",
                           "Microsoft.VSTS.Common.AcceptanceCriteria": "<ul><li>CSV</li><li>UTF-8 &amp; BOM</li></ul>"}}"##,
        )
        .unwrap();
        let parsed = parse_item(&item, &config()).unwrap();
        assert_eq!(parsed.description, "# Goal\n\n<b>kept as typed</b>\n\n## Acceptance criteria\n\n- CSV\n- UTF-8 & BOM");
    }

    #[test]
    fn html_from_the_editor_reads_as_text() {
        // The editor's usual output: styled headings, empty blocks, lists.
        let html = r#"<h2 style="box-sizing:border-box;font-weight:600;">Users</h2><div style="box-sizing:border-box;"><span>User fields</span><br></div><div style="box-sizing:border-box;"></div><div style="box-sizing:border-box;"><ol style="box-sizing:border-box;padding-left:40px;"><li style="box-sizing:border-box;">First Name</li><li style="box-sizing:border-box;">Mobile Phone (for contacts)</li></ol><h3 style="box-sizing:border-box;font-weight:600;">Available Pages</h3></div>"#;
        assert_eq!(html_to_text(html), "## Users\n\nUser fields\n\n1. First Name\n2. Mobile Phone (for contacts)\n\n## Available Pages");
    }

    #[test]
    fn links_keep_their_address_and_scripts_are_dropped() {
        let html = "<p>See <a href=\"https://dev.azure.com/x/_wiki/1?a=1&amp;b=2\">the wiki</a>.</p>\
                    <script>alert('x')</script><style>p{color:red}</style><p>Done&nbsp;&#8212; &lt;ok&gt; &unknown;</p>";
        assert_eq!(html_to_text(html), "See the wiki (https://dev.azure.com/x/_wiki/1?a=1&b=2).\nDone — <ok> &unknown;");
    }

    #[test]
    fn nested_lists_are_indented_and_plain_text_passes_through() {
        assert_eq!(html_to_text("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"), "- a\n  - b\n- c");
        assert_eq!(html_to_text("just text, 2 < 3"), "just text, 2 < 3");
        assert_eq!(html_to_text(""), "");
    }

    #[test]
    fn default_query_names_the_project_safely() {
        let wiql = default_query("Bob's project");
        assert!(wiql.contains("[System.TeamProject] = 'Bob''s project'"));
        assert!(wiql.contains("@Me"));
        assert_eq!(config().effective_query(), default_query("Scheduling Assistant"));
    }

    #[test]
    fn settings_are_trimmed_and_checked() {
        let parsed = AzureConfig::from_json(&json!({ "organization": " https://dev.azure.com/example/ ", "project": " P " }));
        assert_eq!((parsed.organization.as_str(), parsed.project.as_str()), ("https://dev.azure.com/example", "P"));
        assert!(parsed.validate().is_ok() && parsed.is_set());
        assert!(AzureConfig::from_json(&json!({ "organization": "example", "project": "P" })).validate().is_err());
        assert!(!AzureConfig::default().is_set());
    }
}
