//! Qualified names used in code without a `using` directive.

use crate::index::{package_of_type, TypeIndex};
use crate::syntax::{
    dotted_name, enclosing_namespaces, line_of, named_children, namespace_name, qualify,
};
use crate::values::ValueNames;
use archmonitor_plugin_api::{EdgeFact, LanguageFacts, LanguageId, PackageId};
use std::collections::BTreeSet;
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct ReferenceScan<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) index: &'a TypeIndex,
    pub(crate) values: &'a ValueNames<'a>,
}

type Seen = BTreeSet<(u32, String)>;

impl ReferenceScan<'_> {
    /// Add one edge per line and target.
    pub(crate) fn collect(&self, root: Node<'_>, facts: &mut LanguageFacts) {
        self.visit_children(root, "", &mut BTreeSet::new(), facts);
    }

    fn visit_children(
        &self,
        node: Node<'_>,
        namespace: &str,
        seen: &mut Seen,
        facts: &mut LanguageFacts,
    ) {
        // A file-scoped namespace also covers the siblings that follow it, which
        // are there after a syntax error.
        let mut namespace = namespace.to_string();
        for child in named_children(node) {
            match child.kind() {
                "using_directive" => {}
                "file_scoped_namespace_declaration" => {
                    namespace = namespace_name(child, self.source);
                    self.visit_members(child, &namespace, seen, facts);
                }
                "namespace_declaration" => {
                    let name = namespace_name(child, self.source);
                    let nested = qualify(&namespace, &name);
                    self.visit_members(child, &nested, seen, facts);
                }
                _ => self.visit(child, &namespace, seen, facts),
            }
        }
    }

    /// Visit a namespace without reading its own name as a reference. A
    /// file-scoped one holds its members itself, without a body.
    fn visit_members(
        &self,
        node: Node<'_>,
        namespace: &str,
        seen: &mut Seen,
        facts: &mut LanguageFacts,
    ) {
        if let Some(body) = node.child_by_field_name("body") {
            self.visit_children(body, namespace, seen, facts);
            return;
        }
        let name = node.child_by_field_name("name");
        for child in named_children(node) {
            if child.kind() != "using_directive" && Some(child) != name {
                self.visit(child, namespace, seen, facts);
            }
        }
    }

    fn visit(&self, node: Node<'_>, namespace: &str, seen: &mut Seen, facts: &mut LanguageFacts) {
        if !may_be_qualified_name(node.kind()) {
            self.visit_children(node, namespace, seen, facts);
            return;
        }
        if let Some(edge) = self.edge(node, namespace, seen, facts) {
            if seen.insert((edge.line, edge.raw_target.clone())) {
                facts.edges.push(edge);
            }
        }
        self.visit_name_parts(node, namespace, seen, facts);
    }

    /// Visit what a dotted name holds besides its own parts: type arguments, and
    /// the call or other expression that it starts with.
    fn visit_name_parts(
        &self,
        node: Node<'_>,
        namespace: &str,
        seen: &mut Seen,
        facts: &mut LanguageFacts,
    ) {
        for child in named_children(node) {
            if may_be_qualified_name(child.kind()) && dotted_name(node, self.source).is_some() {
                self.visit_name_parts(child, namespace, seen, facts);
            } else {
                self.visit(child, namespace, seen, facts);
            }
        }
    }

    fn edge(
        &self,
        node: Node<'_>,
        namespace: &str,
        seen: &mut Seen,
        facts: &mut LanguageFacts,
    ) -> Option<EdgeFact> {
        let name = dotted_name(node, self.source)?;
        // `[A.Required]` is short for `A.RequiredAttribute`.
        let is_attribute = node
            .parent()
            .is_some_and(|parent| parent.kind() == "attribute");
        let attribute = is_attribute.then(|| format!("{name}Attribute"));
        if self.starts_with_a_value(node, &name) {
            return None;
        }
        let Some(ty) = attribute
            .and_then(|name| self.find(&name, namespace))
            .or_else(|| self.find(&name, namespace))
        else {
            let line = line_of(node);
            if name.contains('.') && seen.insert((line, name.clone())) {
                let from = PackageId::new(&LanguageId::csharp(), namespace);
                facts.qualified.push(extract_common::qualified_library(
                    from, self.file, line, &name,
                ));
            }
            return None;
        };
        let to_package = package_of_type(ty);
        if to_package == namespace {
            return None;
        }
        let language = LanguageId::csharp();
        Some(EdgeFact {
            from_package: PackageId::new(&language, namespace),
            from_file: self.file.to_path_buf(),
            to_package: PackageId::new(&language, to_package),
            to_file: Some(ty.file.clone()),
            line: line_of(node),
            raw_target: ty.qualified_name.clone(),
            in_test: false,
            type_only: false,
        })
    }

    fn starts_with_a_value(&self, node: Node<'_>, name: &str) -> bool {
        let first = name.split('.').next().unwrap_or(name);
        node.kind() == "member_access_expression" && self.values.is_value(node, first)
    }

    fn find(&self, name: &str, namespace: &str) -> Option<&archmonitor_plugin_api::TypeFact> {
        match name.strip_prefix("global::") {
            Some(global) => self.index.longest_qualified_prefix(global),
            None => self.lookup(name, namespace),
        }
    }

    /// C# searches each enclosing namespace, innermost first, then the global one.
    fn lookup(&self, name: &str, namespace: &str) -> Option<&archmonitor_plugin_api::TypeFact> {
        enclosing_namespaces(namespace).find_map(|scope| {
            // Require at least one segment past the scope, so the scope's own
            // name never matches.
            let found = self.index.longest_qualified_prefix(&qualify(scope, name));
            found.filter(|ty| ty.qualified_name.len() > scope.len())
        })
    }
}

fn may_be_qualified_name(kind: &str) -> bool {
    matches!(
        kind,
        "qualified_name" | "alias_qualified_name" | "member_access_expression"
    )
}
