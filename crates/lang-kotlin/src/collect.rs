//! Read one file: its package and types.

use crate::packages::add_file;
use crate::syntax::{child_of_kind, joined_identifiers};
use crate::types::{collect_types, TypeWalk};
use archmonitor_plugin_api::{LanguageFacts, SourceFile};
use tree_sitter::Tree;

pub(crate) fn collect_file(file: &SourceFile, tree: &Tree, facts: &mut LanguageFacts) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let package = child_of_kind(root, "package_header")
        .and_then(|header| child_of_kind(header, "qualified_identifier"))
        .map(|name| joined_identifiers(name, source))
        .unwrap_or_default();
    add_file(facts, &package, &file.relative_path);
    let mut walk = TypeWalk::new(source, &file.relative_path, &package);
    collect_types(root, &mut walk, facts);
}
