//! The types and functions around a function.

use super::function_name;
use crate::ts::node_text;
use tree_sitter::Node;

/// Parts of the node kinds that declare something with functions in it.
const CONTAINERS: &[&str] = &[
    "class",
    "enum",
    "impl_item",
    "interface",
    "mod_item",
    "module",
    "namespace",
    "object_declaration",
    "record",
    "struct",
    "trait",
    "union",
];

#[derive(Clone, Default)]
pub(super) struct Scope {
    names: Vec<String>,
    pub(super) in_function: bool,
}

impl Scope {
    /// The scope of the children of `node`, if it is another one.
    pub(super) fn inside(&self, node: Node<'_>, source: &str, is_function: bool) -> Option<Self> {
        let name = if is_function {
            function_name(node, source)
        } else {
            container_name(node, source)?
        };
        let mut inner = self.clone();
        inner.names.extend(owner(node, source));
        inner.names.push(name);
        inner.in_function |= is_function;
        Some(inner)
    }

    /// The scope as one name, for the function at `node`.
    pub(super) fn path_for(&self, node: Node<'_>, source: &str) -> Option<String> {
        let mut names = self.names.clone();
        names.extend(owner(node, source));
        (!names.is_empty()).then(|| names.join("."))
    }
}

fn container_name(node: Node<'_>, source: &str) -> Option<String> {
    if !CONTAINERS.iter().any(|part| node.kind().contains(part)) {
        return None;
    }
    let name = node.child_by_field_name("name");
    let Some(implementor) = node.child_by_field_name("type") else {
        return name.map(|name| words(name, source));
    };
    // A Rust type may implement several traits with a method of the same name.
    let implementor = words(implementor, source);
    Some(match node.child_by_field_name("trait") {
        Some(contract) => format!("{implementor}({})", words(contract, source)),
        None => implementor,
    })
}

/// The type that a function outside of it names: the receiver in Go, and `Shop` of
/// `Shop::add` in C++.
fn owner(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(receiver) = node.child_by_field_name("receiver") {
        let parameter = receiver.named_child(0)?;
        let owner = parameter.child_by_field_name("type").unwrap_or(parameter);
        return Some(words(owner, source).trim_start_matches('*').to_string());
    }
    let mut declarator = node.child_by_field_name("declarator")?;
    while declarator.kind() != "qualified_identifier" {
        declarator = declarator.child_by_field_name("declarator")?;
    }
    let owner = declarator.child_by_field_name("scope")?;
    Some(words(owner, source))
}

/// The text without line breaks and spaces, so that formatting does not matter.
fn words(node: Node<'_>, source: &str) -> String {
    node_text(node, source).split_whitespace().collect()
}
