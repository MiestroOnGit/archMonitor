//! Macros between `class`, `struct`, or `union` and the name of the type.
//!
//! Macros are not expanded, so tree-sitter reads `class MYLIB_EXPORT Sink { … }`
//! as a function `Sink` that returns a `class MYLIB_EXPORT`, and the rest of the
//! file often as errors. The frontends read such a file with the macro blanked
//! out. Every line and column stays where it is.

use crate::ts::parse_source;
use archmonitor_plugin_api::SourceFile;
use rayon::prelude::*;
use std::borrow::Cow;
use std::ops::Range;
use tree_sitter::{Language, Node, Tree};

const KEYWORDS: [&str; 3] = ["class", "struct", "union"];

/// Blanking the macro of a type can uncover one in a type inside it.
const MAX_ROUNDS: usize = 4;

/// What follows the names in the head of a type.
#[derive(Clone, Copy, PartialEq)]
enum HeadEnd {
    Bases,
    Body,
}

/// The files, with the macros in the heads of their types replaced by spaces.
pub fn without_type_macros<'a>(
    files: &'a [SourceFile],
    language: &Language,
) -> Cow<'a, [SourceFile]> {
    let blanked: Vec<Option<String>> = files
        .par_iter()
        .map(|file| blank_type_macros(&file.contents, language))
        .collect();
    if blanked.iter().all(Option::is_none) {
        return Cow::Borrowed(files);
    }
    let files = files.iter().zip(blanked).map(|(file, contents)| {
        let mut file = file.clone();
        if let Some(contents) = contents {
            file.contents = contents;
        }
        file
    });
    Cow::Owned(files.collect())
}

/// `None` if the text has no such macro, which a look at the text tells for
/// most files without parsing them.
fn blank_type_macros(text: &str, language: &Language) -> Option<String> {
    if !may_have_type_macro(text) {
        return None;
    }
    let mut blanked: Option<String> = None;
    for _ in 0..MAX_ROUNDS {
        let current = blanked.as_deref().unwrap_or(text);
        let Ok(tree) = parse_source(language.clone(), current) else {
            break;
        };
        let macros = type_macros(&tree, current);
        if macros.is_empty() {
            break;
        }
        let mut bytes = current.as_bytes().to_vec();
        for range in macros {
            bytes[range].fill(b' ');
        }
        blanked = Some(String::from_utf8(bytes).ok()?);
    }
    blanked
}

fn may_have_type_macro(text: &str) -> bool {
    let starts_head = |(at, keyword): (usize, &str)| {
        let after = &text[at + keyword.len()..];
        let is_word = !text[..at].ends_with(is_name_char) && !after.starts_with(is_name_char);
        is_word && head_names(after).is_some_and(|(names, _)| names >= 2)
    };
    let mut keywords = KEYWORDS.iter();
    keywords.any(|keyword| text.match_indices(keyword).any(starts_head))
}

fn type_macros(tree: &Tree, source: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    loop {
        found.extend(type_macro(cursor.node(), source));
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// The name in `class NAME` when the name of a type follows, and not a body.
fn type_macro(node: Node<'_>, source: &str) -> Option<Range<usize>> {
    let is_head = matches!(
        node.kind(),
        "class_specifier" | "struct_specifier" | "union_specifier"
    );
    if !is_head || node.child_by_field_name("body").is_some() {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    if name.kind() != "type_identifier" || name.end_byte() != node.end_byte() {
        return None;
    }
    let (names, end) = head_names(source.get(node.end_byte()..)?)?;
    let parent = node.parent()?;
    (names >= 1 && may_define_type(parent.kind(), end)).then(|| name.byte_range())
}

/// Whether `struct A b` in a node of this kind can be the head of a type `b`.
/// `struct A b{}` and `for (struct A b : all)` are variables of the type `A`.
fn may_define_type(parent: &str, end: HeadEnd) -> bool {
    match parent {
        "function_definition" | "type_definition" => true,
        "declaration" | "field_declaration" => end == HeadEnd::Bases,
        _ => false,
    }
}

/// The number of names before the `{` or `:` of a type, without a `final`.
fn head_names(text: &str) -> Option<(usize, HeadEnd)> {
    let mut names = 0;
    let mut last = "";
    let mut rest = skip_space(text);
    while let Some(end) = name_end(rest) {
        (last, rest) = rest.split_at(end);
        rest = skip_space(rest);
        names += 1;
    }
    if last == "final" {
        names -= 1;
    }
    if rest.starts_with('{') {
        Some((names, HeadEnd::Body))
    } else if rest.starts_with(':') && !rest.starts_with("::") {
        Some((names, HeadEnd::Bases))
    } else {
        None
    }
}

fn name_end(text: &str) -> Option<usize> {
    let end = text.find(|ch| !is_name_char(ch)).unwrap_or(text.len());
    (end > 0).then_some(end)
}

fn is_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// The text after white space and comments.
fn skip_space(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        let comment_end = if text.starts_with("//") {
            text.find('\n')
        } else if text.starts_with("/*") {
            text.find("*/").map(|at| at + 2)
        } else {
            return text;
        };
        text = &text[comment_end.unwrap_or(text.len())..];
    }
}

#[cfg(test)]
mod tests {
    use super::{head_names, may_have_type_macro, HeadEnd};

    #[test]
    fn counts_the_names_of_a_type_head() {
        let names = |text| head_names(text).map(|(names, _)| names);
        assert_eq!(names(" EXPORT Sink {"), Some(2));
        assert_eq!(names(" Sink final : public Base {"), Some(1));
        assert_eq!(names(" Sink // a sink\n    : Base"), Some(1));
        assert_eq!(names(" make(int x) {"), None);
        assert_eq!(names(" Sink::write() {"), None);
        assert!(head_names("Sink{").is_some_and(|(_, end)| end == HeadEnd::Body));
    }

    #[test]
    fn looks_for_two_names_after_the_keyword() {
        assert!(may_have_type_macro("class EXPORT Sink {};"));
        assert!(may_have_type_macro("struct PACKED point\n{ int x; };"));
        assert!(may_have_type_macro("class API Fast final: public Sink {};"));
        for text in [
            "class Sink final : public Base {};",
            "struct point { int x; };",
            "struct stat st;",
            "struct point make(int x) { return p; }",
            "template <class T> class Sink {};",
            "subclass EXPORT Sink {",
        ] {
            assert!(!may_have_type_macro(text), "{text}");
        }
    }
}
