//! Dotted names in code. They may name a project type without an import.

use crate::syntax::{line_of, named_children, navigation_name, type_name};
use std::collections::BTreeSet;
use tree_sitter::Node;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Reference {
    pub(crate) line: u32,
    pub(crate) name: String,
}

pub(crate) fn collect_references(root: Node<'_>, source: &str) -> Vec<Reference> {
    let mut found = BTreeSet::new();
    for child in named_children(root) {
        if !matches!(child.kind(), "import" | "package_header") {
            visit(child, source, &mut found);
        }
    }
    found.into_iter().collect()
}

fn visit(node: Node<'_>, source: &str, found: &mut BTreeSet<Reference>) {
    let name = match node.kind() {
        "user_type" => type_name(node, source),
        "navigation_expression" => navigation_name(node, source),
        _ => None,
    };
    let is_chain = name.is_some() && node.kind() == "navigation_expression";
    if let Some(name) = name.filter(|name| name.contains('.')) {
        found.insert(Reference {
            line: line_of(node),
            name,
        });
    }
    // The parts of a chain are shorter forms of the same name.
    if !is_chain {
        for child in named_children(node) {
            visit(child, source, found);
        }
    }
}
