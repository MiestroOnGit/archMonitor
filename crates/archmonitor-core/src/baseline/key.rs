use crate::report::Finding;
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};

/// What makes a finding the same one after unrelated edits. Line numbers and
/// measured values move, so they are not part of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct FindingKey {
    pub(super) rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) package: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub(super) type_name: Option<String>,
    pub(super) message: String,
    /// The dependencies of an accepted cycle. The message names only one path
    /// through them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) dependencies: Vec<String>,
    /// The file of each copy of duplicate code, sorted. Which copy comes first
    /// changes with the names of the files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) places: Vec<String>,
    /// The types and functions around a function. Last, so that functions which
    /// differ in nothing else are next to each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) scope: Option<String>,
}

impl FindingKey {
    pub(super) fn new(finding: &Finding) -> Self {
        if !finding.dependencies.is_empty() {
            return Self {
                rule: finding.rule_id.clone(),
                file: None,
                package: None,
                type_name: None,
                message: "package cycle".into(),
                dependencies: finding.dependencies.clone(),
                places: Vec::new(),
                scope: None,
            };
        }
        if finding.rule_id == "no_duplicate_code" {
            let related = finding.related.iter().map(|copy| &copy.file);
            let places = finding.file.iter().chain(related);
            let mut places: Vec<String> = places.map(|file| slash_path(file)).collect();
            places.sort();
            return Self {
                rule: finding.rule_id.clone(),
                file: None,
                package: None,
                type_name: None,
                message: "duplicate code".into(),
                dependencies: Vec::new(),
                places,
                scope: None,
            };
        }
        // A finding about a whole package names one of its files, and one about a
        // path names its first import. Which one that is changes when files are
        // added or renamed.
        let file = finding
            .file
            .as_deref()
            .filter(|_| !finding.names_an_example());
        Self {
            rule: finding.rule_id.clone(),
            file: file.map(slash_path),
            package: finding.package.clone(),
            type_name: finding.type_name.clone(),
            message: without_numbers(&finding.message),
            dependencies: Vec::new(),
            places: Vec::new(),
            scope: finding.scope.clone(),
        }
    }

    /// Whether a lower value is worse.
    pub(super) fn breaks_a_minimum(&self) -> bool {
        self.rule == "min_interface_implementations"
    }

    /// Whether `other` is duplicate code at some of the places of this one.
    pub(super) fn has_the_places_of(&self, other: &Self) -> bool {
        let mut places = self.places.iter();
        // Both are sorted, and a file is in there once for each copy.
        !other.places.is_empty()
            && other
                .places
                .iter()
                .all(|it| places.any(|place| place == it))
    }

    /// Whether the keys differ in nothing but the scope.
    pub(super) fn is_like(&self, other: &Self) -> bool {
        let without_scope = |key: &Self| Self {
            scope: None,
            ..key.clone()
        };
        without_scope(self) == without_scope(other)
    }

    /// Read an entry that an earlier version wrote as the current one words it.
    pub(super) fn upgrade(&mut self) {
        // Functions used to be recorded as types.
        if self.message.starts_with("function ") {
            self.type_name = None;
        }
        self.message = self.message.replace(" from its source root;", ";");
    }
}

/// Replace free-standing numbers. Digits inside a name such as `api_v2` stay.
fn without_numbers(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut word = String::new();
    for ch in message.chars() {
        if is_word(ch) {
            word.push(ch);
        } else {
            push_word(&mut out, &word);
            word.clear();
            out.push(ch);
        }
    }
    push_word(&mut out, &word);
    out
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '/' | '-' | ':')
}

fn push_word(out: &mut String, word: &str) {
    if !word.is_empty() && word.chars().all(|ch| ch.is_ascii_digit()) {
        out.push('#');
    } else {
        out.push_str(word);
    }
}

#[cfg(test)]
mod tests {
    use super::without_numbers;

    #[test]
    fn only_free_standing_numbers_are_replaced() {
        assert_eq!(
            without_numbers("file src/v2.ts has 413 line(s); maximum is 400"),
            "file src/v2.ts has # line(s); maximum is #"
        );
        assert_eq!(without_numbers("p1 -> p2"), "p1 -> p2");
    }
}
