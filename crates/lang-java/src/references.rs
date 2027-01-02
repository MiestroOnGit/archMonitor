//! Fully qualified names used in code without an `import`.

use crate::index::TypeIndex;
use crate::syntax::{line_of, named_children, qualified_name};
use archmonitor_plugin_api::{EdgeFact, LanguageFacts, LanguageId, PackageId};
use extract_common::JvmPeers;
use std::collections::BTreeSet;
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct ReferenceScan<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) package: &'a str,
    pub(crate) index: &'a TypeIndex<'a>,
    pub(crate) values: std::collections::HashSet<&'a str>,
    pub(crate) kotlin: &'a JvmPeers,
}

impl ReferenceScan<'_> {
    /// Add one edge per line and target.
    pub(crate) fn collect(&self, root: Node<'_>, facts: &mut LanguageFacts) {
        let mut seen = BTreeSet::new();
        self.visit(root, &mut seen, facts);
    }

    fn visit(&self, node: Node<'_>, seen: &mut BTreeSet<(u32, String)>, facts: &mut LanguageFacts) {
        if matches!(node.kind(), "import_declaration" | "package_declaration") {
            return;
        }
        if !may_be_qualified_name(node.kind()) {
            for child in named_children(node) {
                self.visit(child, seen, facts);
            }
            return;
        }
        if let Some(edge) = self
            .edge(node, seen, facts)
            .filter(|edge| seen.insert((edge.line, edge.raw_target.clone())))
        {
            if edge.to_package.as_str().starts_with("kotlin:") {
                let sites = JvmPeers::segments(node, self.source, self.file, &edge.raw_target);
                self.kotlin
                    .record_import(&edge, &sites, self.index.links, facts);
            }
            facts.edges.push(edge);
        }
        self.visit_name_parts(node, seen, facts);
    }

    /// Visit what a dotted name holds besides its own parts: type arguments, and
    /// the call or other expression that it starts with.
    fn visit_name_parts(
        &self,
        node: Node<'_>,
        seen: &mut BTreeSet<(u32, String)>,
        facts: &mut LanguageFacts,
    ) {
        for child in named_children(node) {
            let is_part = child.kind() == "generic_type" || may_be_qualified_name(child.kind());
            if is_part && qualified_name(node, self.source).is_some() {
                self.visit_name_parts(child, seen, facts);
            } else {
                self.visit(child, seen, facts);
            }
        }
    }

    fn edge(
        &self,
        node: Node<'_>,
        seen: &mut BTreeSet<(u32, String)>,
        facts: &mut LanguageFacts,
    ) -> Option<EdgeFact> {
        let name = qualified_name(node, self.source)?;
        let (root, tail) = name.split_once('.')?;
        let chain = node.kind() == "field_access";
        if chain && self.values.contains(root) {
            return None;
        }
        let from_package = PackageId::new(&LanguageId::java(), self.package);
        let (to_package, to_file, raw_target) =
            if let Some(ty) = self.index.longest_qualified_prefix(&name) {
                let sites = JvmPeers::segments(node, self.source, self.file, &name);
                let ty = self.index.indexed_copy(ty, &sites).unwrap_or(ty);
                (
                    ty.package_id.clone(),
                    Some(ty.file.clone()),
                    ty.qualified_name.clone(),
                )
            } else if let Some((package, file)) = self.kotlin.named_in_code(&name) {
                (package, file, name)
            } else {
                let line = line_of(node);
                let has_type = tail
                    .split('.')
                    .any(|part| part.starts_with(char::is_uppercase));
                if (!chain || has_type) && seen.insert((line, name.clone())) {
                    facts.qualified.push(extract_common::qualified_library(
                        from_package,
                        self.file,
                        line,
                        &name,
                    ));
                }
                return None;
            };
        // The name alone, because Java and Kotlin share their packages.
        if to_package.as_str().split_once(':')?.1 == self.package {
            return None;
        }
        Some(EdgeFact {
            from_package,
            from_file: self.file.to_path_buf(),
            to_package,
            to_file,
            line: line_of(node),
            raw_target,
            in_test: false,
            type_only: false,
        })
    }
}

fn may_be_qualified_name(kind: &str) -> bool {
    matches!(
        kind,
        "scoped_type_identifier" | "scoped_identifier" | "field_access"
    )
}
