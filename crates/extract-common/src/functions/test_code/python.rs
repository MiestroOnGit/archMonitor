//! What Python can say about the tests of a whole file or class.

use super::compact;
use super::marks::SKIPS;
use crate::ts::node_text;
use archmonitor_plugin_api::TestFact;
use std::collections::HashSet;
use tree_sitter::Node;

/// Whether the body of a file or class has `pytestmark = pytest.mark.skip`, alone or in a
/// list, or `__test__ = False`.
pub(super) fn skips_all(node: Node<'_>, source: &str) -> bool {
    if !matches!(node.kind(), "module" | "block") {
        return false;
    }
    let mut cursor = node.walk();
    let skips = node.named_children(&mut cursor).any(|statement| {
        let assignment = statement
            .named_child(0)
            .filter(|it| it.kind() == "assignment");
        assignment.is_some_and(|it| is_skip(&compact(node_text(it, source))))
    });
    skips
}

fn is_skip(assignment: &str) -> bool {
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    match assignment.split_once('=') {
        Some(("pytestmark", marks)) => marks.split("mark.").skip(1).any(|mark| {
            let end = mark.find(|ch| !is_word(ch)).unwrap_or(mark.len());
            SKIPS.contains(&&mark[..end])
        }),
        Some(("__test__", value)) => value == "False",
        _ => false,
    }
}

/// Of functions with the same name in the same place, only the last one exists.
pub(super) fn drop_replaced(tests: &mut Vec<TestFact>) {
    let mut seen = HashSet::new();
    let mut kept: Vec<bool> = tests
        .iter()
        .rev()
        .map(|it| it.name.starts_with('<') || seen.insert((it.scope.clone(), it.name.clone())))
        .collect();
    tests.retain(|_| kept.pop().unwrap_or(true));
}
