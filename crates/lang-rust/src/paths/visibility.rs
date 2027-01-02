//! Resolve paths to a specific crate-visible declaration. A module import alone
//! does not prove that any particular function or type in that module was used.
use crate::paths::{line_of, named_children};
use crate::scope::Scope;
use extract_common::{node_text, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Visibility {
    pub(crate) declarations: BTreeMap<String, (PathBuf, u32)>,
    pub(crate) ambiguous: BTreeSet<String>,
}

pub(crate) fn modifier(node: Node<'_>, source: &str) -> String {
    named_children(node)
        .into_iter()
        .find(|n| n.kind() == "visibility_modifier")
        .map(|v| node_text(v, source).split_whitespace().collect())
        .unwrap_or_default()
}

impl Visibility {
    pub(crate) fn record(&mut self, node: Node<'_>, source: &str, scope: &Scope, file: &Path) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        if !matches!(
            modifier(node, source).as_str(),
            "pub(crate)" | "pub(incrate)"
        ) {
            return;
        }
        let path = format!("{}::{}", scope.module, node_text(name, source));
        let declaration = (file.to_path_buf(), line_of(node));
        if self
            .declarations
            .insert(path.clone(), declaration)
            .is_some()
        {
            self.ambiguous.insert(path);
        }
    }
}
