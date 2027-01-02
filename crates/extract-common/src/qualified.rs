//! Evidence for external library patterns, separate from import resolution.

use crate::{node_text, walk_named};
use archmonitor_plugin_api::{PackageId, UnresolvedDependency};
use std::collections::HashSet;
use std::path::Path;
use tree_sitter::Node;

/// Exclude value receivers from dotted expressions. A declared type never
/// starts a member expression with a local variable of that name.
pub fn jvm_values<'a>(root: Node<'_>, source: &'a str) -> HashSet<&'a str> {
    let mut values = HashSet::new();
    walk_named(root, &mut |node| {
        let id = match node.kind() {
            "parameter" | "class_parameter" | "variable_declaration" => node.named_child(0),
            "formal_parameter"
            | "variable_declarator"
            | "catch_formal_parameter"
            | "enhanced_for_statement" => node.child_by_field_name("name"),
            _ => None,
        };
        if let Some(id) = id {
            values.insert(node_text(id, source).trim_matches('`'));
        }
    });
    values
}

pub fn qualified_library(
    package: PackageId,
    file: &Path,
    line: u32,
    name: &str,
) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(package),
        from_file: file.to_path_buf(),
        line,
        target: name.trim_start_matches("global::").to_string(),
        external: true,
        in_test: false,
    }
}
