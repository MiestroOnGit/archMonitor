//! Names of members, parameters, and variables. In `Customer.Address` they win
//! over a namespace called `Customer`.

use crate::syntax::{
    child_of_kind, declaration_name, is_type_declaration, named_children, simple_name,
    type_node_name,
};
use archmonitor_plugin_api::{SourceFile, TypeFact};
use extract_common::{language_from_fn, node_text, parse_source};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tree_sitter::Node;

/// Members of project types. A file is only read again when a name in question
/// may come from it.
pub(crate) struct ValueNames<'a> {
    files: &'a [SourceFile],
    types: &'a [TypeFact],
    read: RefCell<HashMap<PathBuf, Rc<HashMap<String, Members>>>>,
}

#[derive(Default)]
struct Members {
    names: HashSet<String>,
    bases: Vec<String>,
}

impl<'a> ValueNames<'a> {
    /// `types` holds every part of a partial type.
    pub(crate) fn new(files: &'a [SourceFile], types: &'a [TypeFact]) -> Self {
        Self {
            files,
            types,
            read: RefCell::default(),
        }
    }

    /// Whether `name` means a value at `node`.
    pub(crate) fn is_value(&self, node: Node<'_>, name: &str, source: &str) -> bool {
        let mut current = node;
        while let Some(parent) = current.parent() {
            let bound = match parent.kind() {
                _ if is_type_declaration(current.kind()) => {
                    let ty = declaration_name(current, source).unwrap_or_default();
                    self.has_member(ty, name, &mut HashSet::new())
                }
                "declaration_list" => binds(current, name, source),
                // Top-level statements see each other's variables.
                "compilation_unit" => named_children(parent)
                    .into_iter()
                    .any(|child| child.kind() == "global_statement" && binds(child, name, source)),
                _ => false,
            };
            if bound {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Search the parts of a type and its base types. Types are matched by their
    /// simple name, which can only hide an edge and never invent one.
    fn has_member(&self, ty: &str, name: &str, visited: &mut HashSet<String>) -> bool {
        if !visited.insert(ty.to_string()) {
            return false;
        }
        let parts = self.types.iter().filter(|fact| fact.name == ty);
        let files: HashSet<&Path> = parts.map(|fact| fact.file.as_path()).collect();
        files.into_iter().any(|file| {
            let members = self.members(file);
            members.get(ty).is_some_and(|found| {
                found.names.contains(name)
                    || found
                        .bases
                        .iter()
                        .any(|base| self.has_member(base, name, visited))
            })
        })
    }

    fn members(&self, path: &Path) -> Rc<HashMap<String, Members>> {
        if let Some(found) = self.read.borrow().get(path) {
            return Rc::clone(found);
        }
        let mut members = HashMap::new();
        if let Some(file) = self.files.iter().find(|file| file.relative_path == path) {
            let language = language_from_fn(tree_sitter_c_sharp::LANGUAGE);
            if let Ok(tree) = parse_source(language, &file.contents) {
                collect_members(tree.root_node(), &file.contents, &mut members);
            }
        }
        let members = Rc::new(members);
        let mut read = self.read.borrow_mut();
        read.insert(path.to_path_buf(), Rc::clone(&members));
        members
    }
}

fn collect_members(node: Node<'_>, source: &str, found: &mut HashMap<String, Members>) {
    if is_type_declaration(node.kind()) {
        let name = declaration_name(node, source).unwrap_or_default();
        let members = found.entry(name.to_string()).or_default();
        let bases = child_of_kind(node, "base_list");
        members.bases.extend(
            bases
                .map(named_children)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|base| type_node_name(base, source))
                .map(|base| simple_name(&base).to_string()),
        );
        // The parameters of a record or a primary constructor.
        if let Some(part) = child_of_kind(node, "parameter_list") {
            add_bound_names(part, source, &mut members.names);
        }
        let body = node.child_by_field_name("body");
        for member in body.map(named_children).unwrap_or_default() {
            match member.kind() {
                "field_declaration" | "event_field_declaration" => {
                    add_bound_names(member, source, &mut members.names);
                }
                "property_declaration" | "event_declaration" => {
                    let name = declaration_name(member, source);
                    members.names.extend(name.map(str::to_string));
                }
                _ => {}
            }
        }
    }
    for child in named_children(node) {
        collect_members(child, source, found);
    }
}

fn add_bound_names(node: Node<'_>, source: &str, names: &mut HashSet<String>) {
    for_each_bound_name(node, source, &mut |name| {
        names.insert(name.to_string());
    });
}

fn binds(node: Node<'_>, name: &str, source: &str) -> bool {
    let mut found = false;
    if !is_type_declaration(node.kind()) {
        for_each_bound_name(node, source, &mut |bound| found |= bound == name);
    }
    found
}

/// Parameters and variables below `node`, without regard to their blocks.
fn for_each_bound_name(node: Node<'_>, source: &str, visit: &mut impl FnMut(&str)) {
    let field = match node.kind() {
        "implicit_parameter" => {
            visit(node_text(node, source));
            return;
        }
        "foreach_statement" => "left",
        "parameter"
        | "receiver_parameter"
        | "variable_declarator"
        | "parenthesized_variable_designation"
        | "declaration_pattern"
        | "declaration_expression"
        | "catch_declaration"
        | "from_clause"
        | "let_clause"
        | "join_clause" => "name",
        _ => "",
    };
    let mut cursor = node.walk();
    if !field.is_empty() {
        for name in node.children_by_field_name(field, &mut cursor) {
            visit(node_text(name, source));
        }
    }
    for child in named_children(node) {
        for_each_bound_name(child, source, visit);
    }
}
