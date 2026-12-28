//! Kotlin packages, and how the code names them.

use crate::syntax::{child_of_kind, named_children};
use archmonitor_plugin_api::SourceFile;
use extract_common::usage::{Import, Imported, ModuleRules, Place, PlainNames};
use extract_common::{node_text, Node};

pub(super) const RULES: ModuleRules = ModuleRules {
    plain_names: PlainNames::Overloaded,
    has_reexports: false,
    has_shared_files: true,
    root: None,
    is_named: |module, path| module == path,
    // Not `shop.Config.total`, which is in an object.
    is_library: |modules, path| {
        let mut starts = (1..=path.len()).map(|end| &path[..end]);
        !starts.any(|start| modules.paths.contains(start))
    },
};

/// The package of a file.
pub(super) fn module(file: &SourceFile, root: Node<'_>) -> Vec<String> {
    let package = child_of_kind(root, "package_header");
    let name = package.and_then(|it| child_of_kind(it, "qualified_identifier"));
    name.map_or_else(Vec::new, |name| parts(name, &file.contents))
}

pub(super) fn import_of(place: &Place<'_, '_>) -> Option<Import> {
    if place.node.kind() != "import" {
        return None;
    }
    let path = child_of_kind(place.node, "qualified_identifier");
    let mut module = path.map_or_else(Vec::new, |path| parts(path, place.source));
    let mut children = place
        .node
        .children(&mut place.node.walk())
        .collect::<Vec<_>>();
    let has_all = children.drain(..).any(|it| it.kind() == "*");
    Some(match module.pop_if(|_| !has_all) {
        Some(item) => {
            let alias = child_of_kind(place.node, "identifier");
            let alias = alias.map(|it| node_text(it, place.source).to_string());
            let name = alias.unwrap_or_else(|| item.clone());
            Import::new(name, module, Imported::Item(item))
        }
        None => Import::everything(module),
    })
}

/// The names of `a.b.c`.
fn parts(path: Node<'_>, source: &str) -> Vec<String> {
    let parts = named_children(path).into_iter();
    let parts = parts.map(|it| node_text(it, source).trim_matches('`').to_string());
    parts.collect()
}
