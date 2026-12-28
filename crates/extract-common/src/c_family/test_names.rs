//! The names of tests that a macro declares.
//!
//! The macro is the only name that the grammar sees, so all tests of a file would have
//! the same one, and a baseline could not tell them apart.

use super::lexemes::{Kind, Lexeme};
use crate::functions::paired;
use archmonitor_plugin_api::FunctionFact;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A function that a macro declares, such as `TEST_CASE("adds")`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TestName {
    /// First line, counted from 1.
    pub(super) line: u32,
    pub(super) name: String,
}

/// `TEST(Cart, Adds)`, or `TEST_CASE(adds a price)` of
/// `TEST_CASE("adds a price", "[cart]")`: the names up to the first string.
/// `None` if the first argument is neither a name nor a string.
pub(super) fn test_label(text: &str, pieces: &[Lexeme]) -> Option<String> {
    let word = |piece: &Lexeme| text[piece.range()].to_string();
    let name = pieces.first().map(word).unwrap_or_default();
    let arguments = pieces.get(2..pieces.len().max(3) - 1).unwrap_or_default();
    let mut parts = Vec::new();
    for argument in arguments.split(|piece| piece.is(b',')) {
        match argument {
            [first, ..] if first.kind == Kind::Text => {
                let text = word(first);
                let text = text.split_once('"').map_or("", |(_, text)| text);
                let text = text.trim_end_matches('"');
                let text: Vec<&str> = text.split_whitespace().collect();
                parts.push(paired(&text.join(" ")).into_owned());
                break;
            }
            [only] if only.kind == Kind::Word => parts.push(word(only)),
            _ => break,
        }
    }
    (!parts.is_empty()).then(|| format!("{name}({})", parts.join(", ")))
}

/// The names of the tests in each file.
#[derive(Debug, Default)]
pub struct TestNames(pub(super) HashMap<PathBuf, Vec<TestName>>);

impl TestNames {
    /// Name the tests among these functions, also in the scope of the functions inside
    /// them.
    pub fn apply(&self, functions: &mut [FunctionFact]) {
        for index in 0..functions.len() {
            let (test, inside) = functions[index..].split_first_mut().expect("in range");
            let name = self.at(&test.file, test.line);
            // A function inside a test may start on the same line.
            let Some(name) = name.filter(|name| name.starts_with(&test.name)) else {
                continue;
            };
            let (old, new) = (path(test, &test.name), path(test, name));
            let lines = test.line..test.line + test.line_count;
            let inside = inside.iter_mut();
            inside
                .take_while(|it| it.file == test.file && lines.contains(&it.line))
                .for_each(|function| rename_scope(function, &old, &new));
            test.name = name.to_string();
        }
    }

    /// The name of the test at this line.
    pub fn at(&self, file: &Path, line: u32) -> Option<&str> {
        let mut tests = self.0.get(file)?.iter();
        tests
            .find(|test| test.line == line)
            .map(|it| it.name.as_str())
    }
}

fn rename_scope(function: &mut FunctionFact, old: &str, new: &str) {
    let scope = function.scope.as_deref();
    let rest = scope.and_then(|scope| scope.strip_prefix(old));
    if let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with('.')) {
        function.scope = Some(format!("{new}{rest}"));
    }
}

fn path(function: &FunctionFact, name: &str) -> String {
    match &function.scope {
        Some(scope) => format!("{scope}.{name}"),
        None => name.to_string(),
    }
}
