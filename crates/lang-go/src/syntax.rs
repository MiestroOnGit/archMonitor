//! Small readers for tree-sitter-go nodes.

use extract_common::node_text;
use tree_sitter::Node;

/// Package name and type name.
pub(crate) type TypeKey = (String, String);

/// A type name as written, with the import it goes through, if any.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TypeRef {
    pub(crate) qualifier: Option<String>,
    pub(crate) name: String,
}

impl TypeRef {
    /// Read a type node, looking through pointers and type arguments. Slices,
    /// maps, channels, and functions name no single type.
    pub(crate) fn read(node: Node<'_>, source: &str) -> Option<Self> {
        Self::with_node(node, source).map(|(ty, _)| ty)
    }

    /// The name used in collaborator labels excludes pointers and type arguments.
    pub(crate) fn with_node<'a>(node: Node<'a>, source: &str) -> Option<(Self, Node<'a>)> {
        let ty = match node.kind() {
            "type_identifier" => Self {
                qualifier: None,
                name: node_text(node, source).to_string(),
            },
            "qualified_type" => Self {
                qualifier: Some(field_text(node, "package", source)?),
                name: field_text(node, "name", source)?,
            },
            "generic_type" => return Self::with_node(node.child_by_field_name("type")?, source),
            "pointer_type" | "parenthesized_type" => {
                return Self::with_node(node.named_child(0)?, source)
            }
            _ => return None,
        };
        Some((ty, node))
    }

    pub(crate) fn label(&self) -> String {
        match &self.qualifier {
            Some(qualifier) => format!("{qualifier}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

pub(crate) fn field_text(node: Node<'_>, field: &str, source: &str) -> Option<String> {
    node.child_by_field_name(field)
        .map(|child| node_text(child, source).to_string())
}

pub(crate) fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

pub(crate) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// Parameters in a list. `a, b int` declares two.
pub(crate) fn parameter_count(list: Node<'_>) -> usize {
    named_children(list).into_iter().map(names_declared).sum()
}

pub(crate) fn names_declared(parameter: Node<'_>) -> usize {
    if !matches!(
        parameter.kind(),
        "parameter_declaration" | "variadic_parameter_declaration"
    ) {
        return 0;
    }
    let mut cursor = parameter.walk();
    let names = parameter.children_by_field_name("name", &mut cursor);
    names.filter(|name| name.is_named()).count().max(1)
}

/// The type nodes of a result, which is either one type or a list.
pub(crate) fn result_types(function: Node<'_>) -> Vec<Node<'_>> {
    let Some(result) = function.child_by_field_name("result") else {
        return Vec::new();
    };
    if result.kind() != "parameter_list" {
        return vec![result];
    }
    named_children(result)
        .into_iter()
        .filter_map(|item| item.child_by_field_name("type"))
        .collect()
}

pub(crate) fn result_count(function: Node<'_>) -> usize {
    match function.child_by_field_name("result") {
        Some(result) if result.kind() == "parameter_list" => parameter_count(result),
        Some(_) => 1,
        None => 0,
    }
}
