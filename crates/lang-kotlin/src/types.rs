//! Classes, interfaces, and objects.

use crate::injections::{collect_injections, is_value_class, FileText};
use crate::packages::package_id;
use crate::syntax::{
    child_of_kind, has_keyword, has_modifier, last_identifier, line_of, named_children, qualify,
    type_name,
};
use archmonitor_plugin_api::{
    slash_path, LanguageFacts, LanguageId, Site, TypeFact, TypeId, TypeKind,
};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

/// A name after the `:` of a declaration, resolved once all files are known.
pub(crate) struct Supertype {
    pub(crate) implementor: TypeId,
    pub(crate) declaration: Option<Site>,
    pub(crate) site: Option<Site>,
    /// Qualified name of the declaring type.
    pub(crate) scope: String,
    pub(crate) name: String,
    pub(crate) line: u32,
}

/// Which half of a multiplatform type a declaration is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Half {
    Expect,
    Actual,
}

/// A type declaration marked `expect` or `actual`.
pub(crate) struct PlatformType {
    pub(crate) half: Half,
    pub(crate) id: TypeId,
    pub(crate) qualified_name: String,
}

pub(crate) struct TypeWalk<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    package: &'a str,
    pub(crate) supertypes: Vec<Supertype>,
    pub(crate) type_uses: Vec<Supertype>,
    pub(crate) platform_types: Vec<PlatformType>,
    /// Simple names of classes such as `data class Order`.
    pub(crate) data_types: Vec<(String, Site)>,
    pub(crate) declarations: Vec<(Site, usize)>,
    pub(crate) injections: Vec<Vec<Option<Site>>>,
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
            type_uses: Vec::new(),
            platform_types: Vec::new(),
            data_types: Vec::new(),
            declarations: Vec::new(),
            injections: Vec::new(),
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
            record_supertypes(node, (&fact.id, &fact.qualified_name), walk);
            record_platform_half(node, &fact, walk);
            if !walk.in_function {
                facts
                    .visibility
                    .push(archmonitor_plugin_api::VisibilityFact {
                        qualified_name: fact.qualified_name.clone(),
                        file: fact.file.clone(),
                        line: fact.line,
                        internal: has_modifier(node, "internal", walk.source),
                    });
            }
            if let Some(token) = node.child_by_field_name("name") {
                let site = Site::new(walk.file, token.byte_range());
                walk.declarations.push((site.clone(), facts.types.len()));
                if is_value_class(node, walk.source) {
                    walk.data_types.push((fact.name.clone(), site));
                }
            }
            let mut text = FileText {
                source: walk.source,
                file: walk.file,
                sites: &mut walk.injections,
            };
            collect_injections(node, &fact.id, &mut text, facts);
            walk.outer
                .push((fact.id.clone(), fact.qualified_name.clone()));
            facts.types.push(fact);
            walk.in_function = false;
            visit_children(node, walk, facts);
            walk.outer.pop();
        }
        None => {
            if node.kind() == "user_type" || node.kind() == "call_expression" {
                record_type_use(node, walk);
            }
            if node.kind() == "companion_object" {
                record_companion(node, walk);
            }
            walk.in_function |= is_function(node.kind());
            visit_children(node, walk, facts);
        }
    }
    walk.in_function = previous;
}

fn record_type_use(node: Node<'_>, walk: &mut TypeWalk<'_>) {
    let Some((owner, scope)) = walk.outer.last() else {
        return;
    };
    let (name, token) = if node.kind() == "call_expression" {
        let Some(callee) = node.named_child(0).filter(|n| n.kind() == "identifier") else {
            return;
        };
        let name = node_text(callee, walk.source);
        if !name.starts_with(char::is_uppercase) {
            return;
        }
        (name.to_owned(), Some(callee))
    } else {
        let Some(name) = type_name(node, walk.source) else {
            return;
        };
        (name, last_identifier(node))
    };
    if extract_common::is_type_parameter(node, &name, walk.source) {
        return;
    }
    walk.type_uses.push(Supertype {
        implementor: owner.clone(),
        declaration: None,
        site: token.map(|token| Site::new(walk.file, token.byte_range())),
        scope: scope.clone(),
        name,
        line: line_of(node),
    });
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
    // A `fun interface` exists for lambdas, which are no types of their own. An
    // `external` type describes JavaScript code.
    let is_contract = matches!(kind, TypeKind::Interface | TypeKind::AbstractClass)
        && !has_keyword(node, "fun")
        && !has_modifier(node, "external", walk.source);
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

fn record_platform_half(node: Node<'_>, fact: &TypeFact, walk: &mut TypeWalk<'_>) {
    let half = if has_modifier(node, "expect", walk.source) {
        Half::Expect
    } else if has_modifier(node, "actual", walk.source) {
        Half::Actual
    } else {
        return;
    };
    walk.platform_types.push(PlatformType {
        half,
        id: fact.id.clone(),
        qualified_name: fact.qualified_name.clone(),
    });
}

/// `companion object : Factory` implements `Factory` without being a type fact.
fn record_companion(node: Node<'_>, walk: &mut TypeWalk<'_>) {
    let name = node
        .child_by_field_name("name")
        .map_or("Companion", |name| node_text(name, walk.source));
    let qualified_name = qualify(walk.scope(), name);
    let file = slash_path(walk.file);
    let id = TypeId::new(&LanguageId::kotlin(), &file, &qualified_name, line_of(node));
    record_supertypes(node, (&id, &qualified_name), walk);
}

fn record_supertypes(node: Node<'_>, (id, scope): (&TypeId, &str), walk: &mut TypeWalk<'_>) {
    let Some(list) = child_of_kind(node, "delegation_specifiers") else {
        return;
    };
    let declaration = node
        .child_by_field_name("name")
        .map(|token| Site::new(walk.file, token.byte_range()));
    for ty in named_children(list).into_iter().filter_map(supertype_node) {
        let Some(name) = type_name(ty, walk.source) else {
            continue;
        };
        walk.supertypes.push(Supertype {
            implementor: id.clone(),
            declaration: declaration.clone(),
            site: last_identifier(ty).map(|token| Site::new(walk.file, token.byte_range())),
            scope: scope.to_string(),
            name,
            line: line_of(node),
        });
    }
}

/// `Port`, `Base(1)`, or `Port by delegate`.
fn supertype_node(specifier: Node<'_>) -> Option<Node<'_>> {
    let inner = match specifier.kind() {
        "delegation_specifier" => specifier.named_child(0)?,
        _ => specifier,
    };
    match inner.kind() {
        "constructor_invocation" | "explicit_delegation" => inner.named_child(0),
        _ => Some(inner),
    }
}
