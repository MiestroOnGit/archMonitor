//! Classes, interfaces, and objects.

use crate::injections::{collect_injections, FileText};
use crate::packages::package_id;
use crate::syntax::{
    child_of_kind, has_keyword, has_modifier, line_of, named_children, qualify, type_name,
};
use archmonitor_plugin_api::{slash_path, LanguageFacts, LanguageId, TypeFact, TypeId, TypeKind};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

/// A name after the `:` of a declaration, resolved once all files are known.
pub(crate) struct Supertype {
    pub(crate) implementor: TypeId,
    /// Qualified name of the declaring type.
    pub(crate) scope: String,
    pub(crate) name: String,
    pub(crate) line: u32,
}

pub(crate) struct TypeWalk<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    package: &'a str,
    pub(crate) supertypes: Vec<Supertype>,
    outer: Vec<(TypeId, String)>,
    in_function: bool,
}

impl<'a> TypeWalk<'a> {
    pub(crate) fn new(source: &'a str, file: &'a Path, package: &'a str) -> Self {
        Self {
            source,
            file,
            package,
            supertypes: Vec::new(),
            outer: Vec::new(),
            in_function: false,
        }
    }

    fn scope(&self) -> &str {
        self.outer
            .last()
            .map_or(self.package, |(_, qualified)| qualified)
    }
}

pub(crate) fn collect_types(node: Node<'_>, walk: &mut TypeWalk<'_>, facts: &mut LanguageFacts) {
    let previous = walk.in_function;
    match declared_name(node, walk.source) {
        Some(name) => {
            let fact = type_fact(node, name, walk);
            record_supertypes(node, &fact, walk);
            let text = FileText {
                source: walk.source,
                file: walk.file,
            };
            collect_injections(node, &fact.id, text, facts);
            walk.outer
                .push((fact.id.clone(), fact.qualified_name.clone()));
            facts.types.push(fact);
            walk.in_function = false;
            visit_children(node, walk, facts);
            walk.outer.pop();
        }
        None => {
            walk.in_function |= is_function(node.kind());
            visit_children(node, walk, facts);
        }
    }
    walk.in_function = previous;
}

fn visit_children(node: Node<'_>, walk: &mut TypeWalk<'_>, facts: &mut LanguageFacts) {
    for child in named_children(node) {
        collect_types(child, walk, facts);
    }
}

/// The name of a type declaration. A companion object holds the static members
/// of its class, so it is not a type of its own.
fn declared_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "class_declaration" | "object_declaration" => {
            let name = node.child_by_field_name("name")?;
            Some(node_text(name, source).trim_matches('`').to_string())
        }
        "object_literal" => Some(format!("$anon{}", line_of(node))),
        _ => None,
    }
}

fn is_function(kind: &str) -> bool {
    matches!(
        kind,
        "function_body" | "anonymous_initializer" | "secondary_constructor" | "lambda_literal"
    )
}

fn type_fact(node: Node<'_>, name: String, walk: &TypeWalk<'_>) -> TypeFact {
    let language = LanguageId::kotlin();
    let line = line_of(node);
    let qualified_name = qualify(walk.scope(), &name);
    let kind = type_kind(node, walk.source);
    // A `fun interface` exists for lambdas, which are no types of their own.
    let is_contract =
        matches!(kind, TypeKind::Interface | TypeKind::AbstractClass) && !has_keyword(node, "fun");
    let anonymous = node.kind() == "object_literal";
    let is_nested = !walk.outer.is_empty() || walk.in_function || anonymous;
    TypeFact {
        id: TypeId::new(&language, &slash_path(walk.file), &qualified_name, line),
        name,
        qualified_name,
        package_id: package_id(walk.package),
        file: walk.file.to_path_buf(),
        line,
        kind,
        parent_type: walk.outer.last().map(|(id, _)| id.clone()),
        is_contract,
        is_concrete: !matches!(kind, TypeKind::Interface | TypeKind::AbstractClass),
        is_nested,
        nested_in_function: walk.in_function,
        is_static_nested: is_nested
            && !walk.in_function
            && !anonymous
            && !has_modifier(node, "inner", walk.source),
    }
}

fn type_kind(node: Node<'_>, source: &str) -> TypeKind {
    if has_keyword(node, "interface") {
        TypeKind::Interface
    } else if has_modifier(node, "enum", source) {
        TypeKind::Enum
    } else if has_modifier(node, "abstract", source) || has_modifier(node, "sealed", source) {
        TypeKind::AbstractClass
    } else {
        TypeKind::Class
    }
}

fn record_supertypes(node: Node<'_>, fact: &TypeFact, walk: &mut TypeWalk<'_>) {
    let Some(list) = child_of_kind(node, "delegation_specifiers") else {
        return;
    };
    let names = named_children(list)
        .into_iter()
        .filter_map(|item| supertype_name(item, walk.source));
    let found: Vec<Supertype> = names
        .map(|name| Supertype {
            implementor: fact.id.clone(),
            scope: fact.qualified_name.clone(),
            name,
            line: fact.line,
        })
        .collect();
    walk.supertypes.extend(found);
}

/// `Port`, `Base(1)`, or `Port by delegate`.
fn supertype_name(specifier: Node<'_>, source: &str) -> Option<String> {
    let inner = match specifier.kind() {
        "delegation_specifier" => specifier.named_child(0)?,
        _ => specifier,
    };
    match inner.kind() {
        "constructor_invocation" | "explicit_delegation" => {
            type_name(inner.named_child(0)?, source)
        }
        _ => type_name(inner, source),
    }
}
