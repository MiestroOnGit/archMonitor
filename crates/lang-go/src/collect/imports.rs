use super::{Import, PendingFile};
use crate::syntax::{field_text, line_of, named_children};
use archmonitor_plugin_api::Site;
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

pub(super) fn linkname(node: Node<'_>, source: &str, file: &Path) -> Option<Import> {
    if node.start_position().column != 0 {
        return None;
    }
    let text = node_text(node, source);
    let mut parts = text.split_whitespace();
    if parts.next()? != "//go:linkname" {
        return None;
    }
    let _local = parts.next()?;
    let symbol = parts.next()?;
    let (path, name) = symbol.rsplit_once('.')?;
    if path.is_empty() || name.is_empty() || name.contains('/') || parts.next().is_some() {
        return None;
    }
    let start = node.start_byte() + text.rfind(symbol)?;
    Some(Import {
        site: Site::new(file, start..start + path.len()),
        target: None,
        path: path.to_owned(),
        // A linker directive introduces no package name in this file.
        alias: Some(String::new()),
        line: line_of(node),
    })
}

pub(super) fn collect_imports(node: Node<'_>, source: &str, out: &mut PendingFile) {
    if node.kind() != "import_spec" {
        for child in named_children(node) {
            collect_imports(child, source, out);
        }
        return;
    }
    let Some(token) = node.child_by_field_name("path") else {
        return;
    };
    let path = node_text(token, source);
    out.imports.push(Import {
        target: None,
        site: Site::new(
            &out.path,
            token.start_byte() + 1..token.end_byte().saturating_sub(1),
        ),
        path: path.trim_matches(['"', '`']).to_string(),
        alias: field_text(node, "name", source),
        line: line_of(node),
    });
}
