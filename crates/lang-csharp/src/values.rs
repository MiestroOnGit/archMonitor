//! Names of members, parameters, and variables. In `Customer.Address` they win
//! over a namespace called `Customer`.

use crate::syntax::{
    child_of_kind, declaration_name, is_type_declaration, named_children, simple_name,
    type_node_name,
};
use extract_common::node_text;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

/// Members of the project types, by the simple name of the type. The parts of a
/// partial type, and other types of the same name, share one entry.
#[derive(Default)]
pub(crate) struct MemberNames(HashMap<String, Members>);

#[derive(Default)]
struct Members {
    names: HashSet<String>,
    bases: Vec<String>,
}

impl MemberNames {
    pub(crate) fn declare(&mut self, ty: Node<'_>, name: &str, source: &str) {
        let members = self.0.entry(name.to_string()).or_default();
        let bases = child_of_kind(ty, "base_list");
        members.bases.extend(
            bases
                .map(named_children)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|base| type_node_name(base, source))
                .map(|base| simple_name(&base).to_string()),
        );
        // The parameters of a record or a primary constructor.
        if let Some(part) = child_of_kind(ty, "parameter_list") {
            add_bound_names(part, source, &mut members.names);
        }
        let body = ty.child_by_field_name("body");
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

    /// Search a type and its base types. Types are matched by their simple name,
    /// which can only hide an edge and never invent one.
    fn has_member(&self, ty: &str, name: &str, visited: &mut HashSet<String>) -> bool {
        if !visited.insert(ty.to_string()) {
            return false;
        }
        self.0.get(ty).is_some_and(|found| {
            found.names.contains(name)
                || found
                    .bases
                    .iter()
                    .any(|base| self.has_member(base, name, visited))
        })
    }
}

/// What names mean in one file. The names that a member binds are read once,
/// however many dotted names stand in it.
pub(crate) struct ValueNames<'a> {
    members: &'a MemberNames,
    source: &'a str,
    /// By the id of the node that binds them.
    bound: RefCell<HashMap<usize, HashSet<&'a str>>>,
    top_level: OnceCell<HashSet<&'a str>>,
}

impl<'a> ValueNames<'a> {
    pub(crate) fn new(members: &'a MemberNames, source: &'a str) -> Self {
        Self {
            members,
            source,
            bound: RefCell::default(),
            top_level: OnceCell::new(),
        }
    }

    /// Whether `name` means a value at `node`.
    pub(crate) fn is_value(&self, node: Node<'_>, name: &str) -> bool {
        let mut current = node;
        while let Some(parent) = current.parent() {
            let bound = match parent.kind() {
                _ if is_type_declaration(current.kind()) => {
                    let ty = declaration_name(current, self.source).unwrap_or_default();
                    self.members.has_member(ty, name, &mut HashSet::new())
                }
                "declaration_list" => self.binds(current, name),
                // Top-level statements see each other's variables.
                "compilation_unit" => self.top_level(parent).contains(name),
                _ => false,
            };
            if bound {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Whether `node`, a member of a type or a namespace, binds `name` anywhere in it.
    fn binds(&self, node: Node<'_>, name: &str) -> bool {
        let mut bound = self.bound.borrow_mut();
        let names = bound
            .entry(node.id())
            .or_insert_with(|| bound_names(node, self.source));
        names.contains(name)
    }

    fn top_level(&self, root: Node<'_>) -> &HashSet<&'a str> {
        self.top_level.get_or_init(|| {
            let children = named_children(root).into_iter();
            children
                .filter(|child| child.kind() == "global_statement")
                .flat_map(|statement| bound_names(statement, self.source))
                .collect()
        })
    }
}

fn bound_names<'a>(node: Node<'_>, source: &'a str) -> HashSet<&'a str> {
    let mut names = HashSet::new();
    for_each_bound_name(node, source, &mut |name| {
        names.insert(name);
    });
    names
}

fn add_bound_names(node: Node<'_>, source: &str, names: &mut HashSet<String>) {
    for_each_bound_name(node, source, &mut |name| {
        names.insert(name.to_string());
    });
}

/// Parameters and variables below `node`, without regard to their blocks.
fn for_each_bound_name<'a>(node: Node<'_>, source: &'a str, visit: &mut impl FnMut(&'a str)) {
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
