//! Work items named in a message: a link to one, or a bare number like `#4120`.
//! Found by reading the text, without a model.

#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub id: u64,
    /// A link to the item in our organization. A bare `#number` is only a guess.
    pub explicit: bool,
}

const LINK_MARK: &str = "/_workitems/edit/";

/// Every work item the text names, each once, links first.
pub fn find(text: &str, organization: &str) -> Vec<Mention> {
    let mut found: Vec<Mention> = Vec::new();
    let mut add = |id: u64, explicit: bool| {
        if !found.iter().any(|m| m.id == id) {
            found.push(Mention { id, explicit });
        }
    };
    for word in text.split(|c: char| c.is_whitespace() || "()<>[]\"'".contains(c)) {
        if let Some(id) = linked_id(word, organization) {
            add(id, true);
        }
    }
    for id in bare_numbers(text) {
        add(id, false);
    }
    found
}

fn linked_id(word: &str, organization: &str) -> Option<u64> {
    let ours = !organization.is_empty() && word.to_lowercase().starts_with(&organization.to_lowercase());
    let at = word.find(LINK_MARK)?;
    let digits: String = word[at + LINK_MARK.len()..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|_| ours)
}

/// `#4120`, but not `issue#4120` and not `#4120abc`.
fn bare_numbers(text: &str) -> Vec<u64> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    for (at, c) in chars.iter().enumerate() {
        let starts_a_word = at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '/');
        if *c != '#' || !starts_a_word {
            continue;
        }
        let digits: String = chars[at + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
        let ends_a_word = chars.get(at + 1 + digits.len()).is_none_or(|c| !c.is_alphanumeric());
        if (1..=9).contains(&digits.len()) && ends_a_word {
            found.extend(digits.parse::<u64>());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORG: &str = "https://dev.azure.com/acme";

    #[test]
    fn links_to_our_organization_are_explicit() {
        let text = "See https://dev.azure.com/Acme/Shop%20Front/_workitems/edit/4120/ and (https://dev.azure.com/acme/x/_workitems/edit/7).";
        assert_eq!(find(text, ORG), [Mention { id: 4120, explicit: true }, Mention { id: 7, explicit: true }]);
    }

    #[test]
    fn links_to_other_organizations_are_ignored() {
        assert_eq!(find("https://dev.azure.com/other/p/_workitems/edit/5", ORG), []);
        assert_eq!(find("https://dev.azure.com/acme/p/_workitems/edit/5", ""), []);
    }

    #[test]
    fn bare_numbers_are_guesses_and_each_item_is_named_once() {
        let text = "CSV export, see #4120 and #4120, not C#7 or #12ab or url/#9. Also #88.";
        assert_eq!(find(text, ORG), [Mention { id: 4120, explicit: false }, Mention { id: 88, explicit: false }]);
        let both = "https://dev.azure.com/acme/p/_workitems/edit/4120 aka #4120";
        assert_eq!(find(both, ORG), [Mention { id: 4120, explicit: true }]);
    }
}
