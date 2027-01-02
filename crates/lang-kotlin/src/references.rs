//! Dotted names in code. They may name a project type without an import.

use crate::syntax::{line_of, named_children, navigation_name, type_name};
use archmonitor_plugin_api::Site;
use extract_common::JvmPeers;
use std::collections::BTreeMap;
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct Reference {
    pub(crate) line: u32,
    pub(crate) name: String,
    pub(crate) sites: Vec<Site>,
}

pub(crate) fn collect_references(root: Node<'_>, source: &str, file: &Path) -> Vec<Reference> {
    let mut found = BTreeMap::new();
    let values = extract_common::jvm_values(root, source);
    for child in named_children(root) {
        if !matches!(child.kind(), "import" | "package_header") {
            visit(child, source, file, &values, &mut found);
        }
    }
    found
        .into_iter()
        .map(|((line, name), sites)| Reference { line, name, sites })
        .collect()
}

fn visit(
    node: Node<'_>,
    source: &str,
    file: &Path,
    values: &std::collections::HashSet<&str>,
    found: &mut BTreeMap<(u32, String), Vec<Site>>,
) {
    let name = match node.kind() {
        "user_type" => type_name(node, source),
        "navigation_expression" => navigation_name(node, source),
        _ => None,
    };
    let is_chain = name.is_some() && node.kind() == "navigation_expression";
    if let Some(name) = name.filter(|name| name.contains('.')) {
        if is_chain
            && name
                .split('.')
                .next()
                .is_some_and(|first| values.contains(first))
        {
            return;
        }
        let sites = JvmPeers::segments(node, source, file, &name);
        found.entry((line_of(node), name)).or_insert(sites);
    }
    // The parts of a chain are shorter forms of the same name.
    if !is_chain {
        for child in named_children(node) {
            visit(child, source, file, values, found);
        }
    }
}
