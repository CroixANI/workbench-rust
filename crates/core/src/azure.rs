//! Azure DevOps as the place work items come from.
//!
//! Work items are read with the official `az` CLI (`az boards ...`), started as
//! a child process: the program never sees a password or a token, `az login` is
//! the user's own business. Turning the CLI's JSON into `WorkItem`s is done by
//! pure functions (`parse_list`, `parse_item`, `html_to_text`).
//!
//! Settings live under `"azure"` in `config.json`:
//!   organization   https://dev.azure.com/<name>
//!   project        the project's name

use crate::process;
use serde_json::{json, Value};

const ENV_KEY: &str = "WORKBENCH_AZ_BIN";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AzureConfig {
    pub organization: String,
    pub project: String,
}

impl AzureConfig {
    pub fn from_json(v: &Value) -> AzureConfig {
        let text = |key: &str| v[key].as_str().unwrap_or("").trim().to_string();
        AzureConfig { organization: text("organization").trim_end_matches('/').to_string(), project: text("project") }
    }

    /// What is saved in `config.json`.
    pub fn to_json(&self) -> Value {
        json!({ "organization": self.organization, "project": self.project })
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

    /// The page of a work item in the browser.
    pub fn web_url(&self, id: u64) -> String {
        format!("{}/{}/_workitems/edit/{id}", self.organization, encode_path(&self.project))
    }
}

/// How many search results are kept: the most recently changed ones.
const SEARCH_LIMIT: usize = 20;

/// WIQL for work items whose title contains the text, or whose number it is,
/// most recently changed first. The project is written out: `az` does not
/// fill in the `@project` macro.
pub fn search_query(project: &str, text: &str) -> String {
    let quoted = |value: &str| value.replace('\'', "''");
    let text = text.trim();
    let by_number = match text.trim_start_matches('#').parse::<u64>() {
        Ok(id) => format!(" or [System.Id] = {id}"),
        Err(_) => String::new(),
    };
    format!(
        "select [System.Id], [System.WorkItemType], [System.Title], [System.State] from WorkItems \
         where [System.TeamProject] = '{}' and ([System.Title] contains '{}'{by_number}) \
         and [System.State] <> 'Removed' order by [System.ChangedDate] desc",
        quoted(project),
        quoted(text)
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

    /// The item as a file an assistant can read: what it is, then its text.
    pub fn to_markdown(&self) -> String {
        let description = if self.description.is_empty() { "(no description)" } else { self.description.as_str() };
        format!(
            "# {} {}: {}\n\nState: {}\nLink: {}\n\n{}\n",
            self.kind, self.id, self.title, self.state, self.url, description
        )
    }
}

/// Work items found by title or number. `az` prints an empty result as
/// nothing at all, not as `[]`.
pub fn search(config: &AzureConfig, text: &str) -> Result<Vec<WorkItem>, String> {
    let wiql = search_query(&config.project, text);
    let out = az(&["boards", "query", "--org", &config.organization, "--wiql", &wiql])?;
    let printed_nothing = out.trim().is_empty();
    if printed_nothing {
        return Ok(Vec::new());
    }
    let parsed: Value =
        serde_json::from_str(&out).map_err(|e| format!("az printed something that is not JSON: {e}"))?;
    let mut items = parse_list(&parsed, config);
    items.truncate(SEARCH_LIMIT);
    Ok(items)
}

/// One work item with all its fields, as it is right now.
pub fn show(config: &AzureConfig, id: u64) -> Result<WorkItem, String> {
    let out = az(&["boards", "work-item", "show", "--org", &config.organization, "--id", &id.to_string()])?;
    let parsed: Value =
        serde_json::from_str(&out).map_err(|e| format!("az printed something that is not JSON: {e}"))?;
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

/// One work item from the CLI's JSON. Long fields are HTML, except in newer
/// organizations that keep them as Markdown, which is taken as it is.
pub fn parse_item(v: &Value, config: &AzureConfig) -> Option<WorkItem> {
    let fields = &v["fields"];
    let id = v["id"].as_u64().or_else(|| fields["System.Id"].as_u64())?;
    let text = |key: &str| fields[key].as_str().unwrap_or("").trim().to_string();
    let long = |key: &str| {
        let raw = fields[key].as_str().unwrap_or("");
        let markdown = v["multilineFieldsFormat"][key].as_str().is_some_and(|f| f.eq_ignore_ascii_case("markdown"));
        if markdown {
            raw.trim().to_string()
        } else {
            html_to_text(raw)
        }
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
    let mut page = Page::default();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        page.text(&rest[..start]);
        rest = &rest[start + 1..];
        rest = match tag_length(rest) {
            Some(length) => page.tag(&rest[..length], &rest[length + 1..]),
            None => {
                page.out.push('<');
                rest
            }
        };
    }
    page.text(rest);
    tidy(&page.out)
}

/// How long the tag is that starts here, without its `>`. `None` when this is
/// not a tag at all: in `2 < 3` the `<` is text.
fn tag_length(after_bracket: &str) -> Option<usize> {
    let starts_a_tag = after_bracket.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
    after_bracket.find('>').filter(|_| starts_a_tag)
}

/// The text being built, and what is open at this point of the HTML.
#[derive(Default)]
struct Page {
    out: String,
    /// One entry per open list: `Some(n)` is the next number of an ordered list.
    lists: Vec<Option<u32>>,
    /// Addresses of the links that are open.
    links: Vec<String>,
}

impl Page {
    /// Add text. Line breaks in HTML source are just spaces, and spaces do not repeat.
    fn text(&mut self, raw: &str) {
        let mut last_space = self.out.is_empty() || self.out.ends_with([' ', '\n']);
        for c in decode_entities(raw).chars() {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && last_space {
                continue;
            }
            last_space = c == ' ';
            self.out.push(c);
        }
    }

    /// Act on one tag (given without its brackets) and return the input that is
    /// left to read: all of `after`, except that the content of a script or a
    /// style is skipped, because it is never text.
    fn tag<'a>(&mut self, tag: &str, after: &'a str) -> &'a str {
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let name = name.to_ascii_lowercase();
        match (name.as_str(), closing) {
            ("script" | "style", false) => return after_element(after, &name),
            ("br", _) => self.out.push('\n'),
            ("p" | "div" | "tr" | "table" | "blockquote" | "pre", _) => block(&mut self.out, 1),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", _) => self.heading(closing),
            ("ol" | "ul", false) => self.list_start(name == "ol"),
            ("ol" | "ul", true) => self.list_end(),
            ("li", false) => self.list_item(),
            ("td" | "th", true) => self.out.push('\t'),
            ("a", false) => self.links.push(attribute(tag, "href").unwrap_or_default()),
            ("a", true) => self.link_end(),
            _ => {}
        }
        after
    }

    fn heading(&mut self, closing: bool) {
        block(&mut self.out, 2);
        if !closing {
            self.out.push_str("## ");
        }
    }

    fn list_start(&mut self, ordered: bool) {
        if self.lists.is_empty() {
            block(&mut self.out, 2);
        }
        self.lists.push(ordered.then_some(1));
    }

    fn list_end(&mut self) {
        self.lists.pop();
        block(&mut self.out, if self.lists.is_empty() { 2 } else { 1 });
    }

    fn list_item(&mut self) {
        block(&mut self.out, 1);
        self.out.push_str(&"  ".repeat(self.lists.len().saturating_sub(1)));
        match self.lists.last_mut() {
            Some(Some(number)) => {
                self.out.push_str(&format!("{number}. "));
                *number += 1;
            }
            _ => self.out.push_str("- "),
        }
    }

    /// A link keeps its address after its text, unless the text already is the address.
    fn link_end(&mut self) {
        let address = self.links.pop().filter(|href| href.starts_with("http") && !self.out.ends_with(href.as_str()));
        if let Some(address) = address {
            self.out.push_str(&format!(" ({address})"));
        }
    }
}

/// The input after the end tag of the element `name` that has just been opened.
fn after_element<'a>(input: &'a str, name: &str) -> &'a str {
    let end_tag = format!("</{name}");
    match input.to_ascii_lowercase().find(&end_tag) {
        Some(at) => input[at..].split_once('>').map(|(_, after)| after).unwrap_or(""),
        None => "",
    }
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
        AzureConfig { organization: "https://dev.azure.com/example".into(), project: "Scheduling Assistant".into() }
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
        let unassigned_without_description = &items[1];
        assert_eq!(
            (unassigned_without_description.assigned.as_str(), unassigned_without_description.description.as_str()),
            ("", "")
        );
    }

    #[test]
    fn an_item_reads_as_a_file_without_personal_data() {
        let items = parse_list(&serde_json::from_str(QUERY_OUTPUT).unwrap(), &config());
        let file = items[0].to_markdown();
        assert!(file.starts_with("# Task 53: T: [BE] Add User entity\n\nState: New\nLink: https://"));
        assert!(file.contains("1. Ensure that `User` class"));
        assert!(!file.contains("example.com") && !file.contains("Alex"));
        assert!(items[1].to_markdown().ends_with("(no description)\n"));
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
        assert_eq!(
            parsed.description,
            "# Goal\n\n<b>kept as typed</b>\n\n## Acceptance criteria\n\n- CSV\n- UTF-8 & BOM"
        );
    }

    /// The editor's usual output: styled headings, empty blocks, lists.
    #[test]
    fn html_from_the_editor_reads_as_text() {
        let html = r#"<h2 style="box-sizing:border-box;font-weight:600;">Users</h2><div style="box-sizing:border-box;"><span>User fields</span><br></div><div style="box-sizing:border-box;"></div><div style="box-sizing:border-box;"><ol style="box-sizing:border-box;padding-left:40px;"><li style="box-sizing:border-box;">First Name</li><li style="box-sizing:border-box;">Mobile Phone (for contacts)</li></ol><h3 style="box-sizing:border-box;font-weight:600;">Available Pages</h3></div>"#;
        assert_eq!(
            html_to_text(html),
            "## Users\n\nUser fields\n\n1. First Name\n2. Mobile Phone (for contacts)\n\n## Available Pages"
        );
    }

    #[test]
    fn links_keep_their_address_and_scripts_are_dropped() {
        let html = "<p>See <a href=\"https://dev.azure.com/x/_wiki/1?a=1&amp;b=2\">the wiki</a>.</p>\
                    <script>alert('x')</script><style>p{color:red}</style><p>Done&nbsp;&#8212; &lt;ok&gt; &unknown;</p>";
        assert_eq!(
            html_to_text(html),
            "See the wiki (https://dev.azure.com/x/_wiki/1?a=1&b=2).\nDone — <ok> &unknown;"
        );
    }

    #[test]
    fn nested_lists_are_indented_and_plain_text_passes_through() {
        assert_eq!(html_to_text("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"), "- a\n  - b\n- c");
        assert_eq!(html_to_text("just text, 2 < 3"), "just text, 2 < 3");
        assert_eq!(html_to_text(""), "");
    }

    #[test]
    fn search_names_the_project_and_the_text_safely() {
        let wiql = search_query("Bob's project", " it's ");
        assert!(wiql.contains("[System.TeamProject] = 'Bob''s project'"));
        assert!(wiql.contains("[System.Title] contains 'it''s')"));
        assert!(search_query("P", "#4120").contains("contains '#4120' or [System.Id] = 4120)"));
    }

    #[test]
    fn settings_are_trimmed_and_checked() {
        let parsed =
            AzureConfig::from_json(&json!({ "organization": " https://dev.azure.com/example/ ", "project": " P " }));
        assert_eq!((parsed.organization.as_str(), parsed.project.as_str()), ("https://dev.azure.com/example", "P"));
        assert!(parsed.validate().is_ok() && parsed.is_set());
        assert!(AzureConfig::from_json(&json!({ "organization": "example", "project": "P" })).validate().is_err());
        assert!(!AzureConfig::default().is_set());
    }
}
