//! Types that carry a value instead of a collaborator.

use archmonitor_plugin_api::{Site, SourceLinks};
use std::collections::HashSet;
use tree_sitter::Node;

/// The types of one language that `max_injected_dependencies` leaves out.
pub struct PlainTypes {
    /// Strings, numbers, booleans, and times.
    pub values: &'static [&'static str],
    /// Names that are as plain as the types inside them, such as `List` and
    /// `Optional`, and keywords such as `const`.
    pub wrappers: &'static [&'static str],
}

impl PlainTypes {
    /// Whether the source text of a type names nothing but plain values:
    /// `Map<String, Integer>`, but not `List<Handler>` or a function.
    pub fn holds(&self, ty: &str) -> bool {
        let words = words(ty);
        !is_function(ty) && !words.is_empty() && words.iter().all(|word| self.is_plain(word))
    }

    /// A service can have the same name as a built-in type, even inside a wrapper.
    /// Only pass the original type text and its exact source span.
    pub fn has_project_type(&self, ty: &str, site: &Site, links: &dyn SourceLinks) -> bool {
        if ty.len() != site.bytes.len() {
            return false;
        }
        words(ty).into_iter().any(|word| {
            let Word::Name(name) = word else { return false };
            let offset = name.as_ptr() as usize - ty.as_ptr() as usize;
            let start = site.bytes.start + offset;
            let token = Site::new(&site.file, start..start + name.len());
            links
                .reference(&token, archmonitor_plugin_api::LinkUse::Injection, false)
                .is_some()
        })
    }

    /// Whether a type names one of the `data` types and nothing else but plain values.
    pub(crate) fn holds_data(&self, ty: &str, data: &HashSet<&str>) -> bool {
        self.holds_data_by(ty, false, |_, name| data.contains(name).then_some(true))
    }

    /// Only an unknown name can fall back to a built-in value or wrapper. A
    /// known service makes the whole type a collaborator.
    pub(crate) fn holds_data_by(
        &self,
        ty: &str,
        allow_plain: bool,
        mut is_data: impl FnMut(usize, &str) -> Option<bool>,
    ) -> bool {
        if is_function(ty) {
            return false;
        }
        let words = words(ty);
        let mut found = allow_plain && !words.is_empty();
        for word in words {
            // Each word is a slice of this type, including repeated names.
            let data = match word {
                Word::Name(name) => is_data(name.as_ptr() as usize - ty.as_ptr() as usize, name),
                Word::Literal => None,
            };
            match data {
                Some(true) => found = true,
                None if self.is_plain(&word) => {}
                _ => return false,
            }
        }
        found
    }

    fn is_plain(&self, word: &Word<'_>) -> bool {
        match word {
            Word::Name(name) => self.values.contains(name) || self.wrappers.contains(name),
            Word::Literal => true,
        }
    }
}

/// Whether a default value tells that a parameter is plain, as in `retries = 3`.
/// `null` and `None` tell nothing.
pub fn is_plain_literal(node: Node<'_>) -> bool {
    match node.kind() {
        "string"
        | "template_string"
        | "concatenated_string"
        | "number"
        | "integer"
        | "float"
        | "true"
        | "false" => true,
        "unary_expression" | "unary_operator" => node
            .child_by_field_name("argument")
            .is_some_and(is_plain_literal),
        _ => false,
    }
}

fn is_function(ty: &str) -> bool {
    ty.contains("->") || ty.contains("=>")
}

enum Word<'a> {
    /// A name without its qualifier: `string` for `std::string`.
    Name(&'a str),
    /// A quoted string or a number, as in `'on' | 'off'` or `[u8; 4]`.
    Literal,
}

fn words(ty: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut rest = ty;
    while let Some(first) = rest.chars().next() {
        let (word, after) = rest.split_at(word_length(rest, first));
        if is_quote(first) || first.is_ascii_digit() {
            words.push(Word::Literal);
        } else if is_name_char(first) && !is_qualifier(after) && !is_label(after) {
            words.push(Word::Name(word));
        }
        rest = after;
    }
    words
}

fn word_length(rest: &str, first: char) -> usize {
    let start = first.len_utf8();
    let end = if is_quote(first) {
        rest[start..].find(first).map(|end| start + end + 1)
    } else if first == '@' {
        // The name of an annotation, as in `@Nullable String`, is no type.
        let is_end = |ch: char| !is_name_char(ch) && ch != '.';
        rest[start..].find(is_end).map(|end| start + end)
    } else if is_name_char(first) {
        rest.find(|ch| !is_name_char(ch))
    } else {
        Some(start)
    };
    end.unwrap_or(rest.len())
}

fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '`')
}

fn is_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

/// `std` in `std::string` and `java` in `java.lang.String`.
fn is_qualifier(after: &str) -> bool {
    after.starts_with("::") || (after.starts_with('.') && !after.starts_with(".."))
}

/// `host` in `{ host: string }` and `port` in `{ port?: number }`.
fn is_label(after: &str) -> bool {
    after.strip_prefix('?').unwrap_or(after).starts_with(':')
}
