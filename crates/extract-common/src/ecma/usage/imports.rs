//! What JavaScript and TypeScript code imports from other files of the project.

use super::named_children;
use crate::ts::node_text;
use crate::usage::{module_beside, Import, Imported, Place};

/// The endings that an import may give a file.
const ENDINGS: &[&str] = &["cjs", "cts", "js", "jsx", "mjs", "mts", "ts", "tsx"];

/// The names that an import or `export … from` gives. Only a relative path tells which file
/// it is.
pub(super) fn imports(place: &Place<'_, '_>) -> Vec<Import> {
    if !matches!(place.node.kind(), "import_statement" | "export_statement") {
        return Vec::new();
    }
    let source = place.node.child_by_field_name("source");
    let path = source.map(|it| node_text(it, place.source).trim_matches(['"', '\'', '`']));
    let Some(module) = path.map(|path| module_at(place, path)) else {
        return Vec::new();
    };
    let import = |name: &str, what| Import {
        name: name.to_string(),
        // An empty one is unknown.
        module: module.clone().unwrap_or_default(),
        is_ours: true,
        what,
        is_shared: true,
    };
    let text = |node| node_text(node, place.source);
    let mut found = Vec::new();
    let mut waiting = named_children(place.node);
    let is_export = place.node.kind() == "export_statement";
    if is_export && !waiting.iter().any(|it| it.kind().contains("export")) {
        found.push(import("*", Imported::Everything));
    }
    while let Some(node) = waiting.pop() {
        match node.kind() {
            "export_specifier" | "import_specifier" => {
                let name = node.child_by_field_name("name").map(text);
                let alias = node.child_by_field_name("alias").map(text);
                let item = name.unwrap_or_default();
                let what = Imported::Item(item.to_string());
                found.push(import(alias.unwrap_or(item), what));
            }
            "namespace_export" | "namespace_import" => {
                let name = named_children(node).first().copied();
                found.extend(name.map(|name| import(text(name), Imported::Module)));
            }
            "export_clause" | "import_clause" | "named_imports" => {
                waiting.extend(named_children(node));
            }
            _ => {}
        }
    }
    found
}

fn module_at(place: &Place<'_, '_>, path: &str) -> Option<Vec<String>> {
    let is_relative =
        path.starts_with("./") || path.starts_with("../") || path == "." || path == "..";
    if !is_relative {
        return None;
    }
    let mut parts: Vec<&str> = path
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    let levels = parts.iter().filter(|part| **part == "..").count();
    parts.retain(|part| *part != "..");
    if let Some((name, ending)) = parts.last().and_then(|last| last.rsplit_once('.')) {
        if ENDINGS.contains(&ending) {
            parts.pop();
            parts.push(name);
        }
    }
    parts.pop_if(|last| *last == "index");
    Some(module_beside(place.file, levels, &parts))
}
