//! Read one file into pending declarations.

use crate::packages::Packages;
use crate::syntax::{field_text, line_of, named_children};
use archmonitor_plugin_api::SourceFile;
use extract_common::node_text;
use std::collections::HashMap;
use std::path::PathBuf;
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) packages: Packages,
    /// The name in each package clause, which may differ from the directory.
    pub(crate) clauses: HashMap<String, String>,
    pub(crate) files: Vec<PendingFile>,
}

pub(crate) struct PendingFile {
    pub(crate) path: PathBuf,
    pub(crate) package: String,
    pub(crate) imports: Vec<Import>,
}

pub(crate) struct Import {
    pub(crate) path: String,
    pub(crate) line: u32,
}

pub(crate) fn collect_file(file: &SourceFile, tree: &Tree, pending: &mut Pending) {
    let source = file.contents.as_str();
    let children = named_children(tree.root_node());
    let clause = children
        .iter()
        .find(|child| child.kind() == "package_clause")
        .and_then(|child| child.named_child(0))
        .map(|name| node_text(name, source))
        .unwrap_or_default();
    let package = pending.packages.add_file(&file.relative_path, clause);
    pending
        .clauses
        .entry(package.clone())
        .or_insert_with(|| clause.to_string());

    let mut out = PendingFile {
        path: file.relative_path.clone(),
        package,
        imports: Vec::new(),
    };
    for child in children {
        if child.kind() == "import_declaration" {
            collect_imports(child, source, &mut out.imports);
        }
    }
    pending.files.push(out);
}

fn collect_imports(node: Node<'_>, source: &str, out: &mut Vec<Import>) {
    if node.kind() != "import_spec" {
        for child in named_children(node) {
            collect_imports(child, source, out);
        }
        return;
    }
    let Some(path) = field_text(node, "path", source) else {
        return;
    };
    out.push(Import {
        path: path.trim_matches(['"', '`']).to_string(),
        line: line_of(node),
    });
}
