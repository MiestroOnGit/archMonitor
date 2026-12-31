use crate::pending::Parameter;
use crate::plain::{is_function_pointer, is_plain_parameter};
use archmonitor_plugin_api::TypeKind;
use extract_common::node_text;
use tree_sitter::Node;

pub(crate) struct FunctionInfo {
    pub(crate) name: String,
    pub(crate) owner: Option<std::ops::Range<usize>>,
    pub(crate) class_name: Option<String>,
    pub(crate) qualified_class: Option<String>,
    pub(crate) collaborators: Vec<Parameter>,
    pub(crate) has_return_type: bool,
    pub(crate) is_destructor: bool,
    pub(crate) is_constructor_out_of_line: bool,
    pub(crate) pure_virtual: bool,
}

pub(crate) fn function_info(node: Node<'_>, source: &str) -> Option<FunctionInfo> {
    let declarator = find_function_declarator(node)?;
    let name_node = declarator.child_by_field_name("declarator")?;
    let raw_name = declarator_name(name_node, source);
    let is_destructor = raw_name.contains('~') || name_node.kind() == "destructor_name";
    let (class_name, qualified_class, simple) = split_function_name(&raw_name);
    let is_constructor_out_of_line = class_name
        .as_ref()
        .map(|class| class == &simple)
        .unwrap_or(false);
    let params = declarator
        .child_by_field_name("parameters")
        .map(|list| parameter_types(list, source))
        .unwrap_or_default();
    Some(FunctionInfo {
        name: simple,
        owner: owner_token(name_node).map(|n| n.byte_range()),
        class_name,
        qualified_class,
        collaborators: params,
        has_return_type: node.child_by_field_name("type").is_some(),
        is_destructor,
        is_constructor_out_of_line,
        pure_virtual: is_pure_virtual_member(node, source),
    })
}

/// The owner is the last qualifier in ns::Owner::Owner.
fn owner_token(mut name: Node<'_>) -> Option<Node<'_>> {
    while let Some(inner) = name.child_by_field_name("name") {
        if inner.kind() != "qualified_identifier" {
            break;
        }
        name = inner;
    }
    name.child_by_field_name("scope").map(type_token)
}

fn find_function_declarator(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "function_declarator" {
        return Some(node);
    }
    if let Some(declarator) = node.child_by_field_name("declarator") {
        if let Some(found) = find_function_declarator(declarator) {
            return Some(found);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_function_declarator(child) {
            return Some(found);
        }
    }
    None
}

pub(crate) fn declarator_name(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "field_identifier" | "type_identifier" | "destructor_name" => {
            node_text(node, source).to_string()
        }
        "qualified_identifier" => node_text(node, source).replace(' ', ""),
        _ => nested_declarator_name(node, source),
    }
}

fn nested_declarator_name(node: Node<'_>, source: &str) -> String {
    if let Some(inner) = node.child_by_field_name("declarator") {
        return declarator_name(inner, source);
    }
    if let Some(name) = node.child_by_field_name("name") {
        return declarator_name(name, source);
    }
    node_text(node, source).to_string()
}

fn split_function_name(raw: &str) -> (Option<String>, Option<String>, String) {
    let cleaned = raw.trim();
    if let Some((scope, name)) = cleaned.rsplit_once("::") {
        let class = scope.rsplit("::").next().unwrap_or(scope).to_string();
        (
            Some(class),
            Some(scope.to_string()),
            name.trim_start_matches('~').to_string(),
        )
    } else {
        (None, None, cleaned.trim_start_matches('~').to_string())
    }
}

fn parameter_types(list: Node<'_>, source: &str) -> Vec<Parameter> {
    let mut names = Vec::new();
    let mut cursor = list.walk();
    for child in list.named_children(&mut cursor) {
        if let Some(name) = parameter_collaborator(child, source) {
            names.push(name);
        }
    }
    names
}

fn parameter_collaborator(child: Node<'_>, source: &str) -> Option<Parameter> {
    if !is_parameter_declaration(child) {
        return None;
    }
    let ty = child.child_by_field_name("type");
    let type_text = ty.map(|n| node_text(n, source).trim()).unwrap_or_default();
    if type_text == "void" && child.child_by_field_name("declarator").is_none() {
        return None;
    }
    if type_text.is_empty() || is_function_pointer(child) {
        Some(Parameter {
            plain: false,
            label: node_text(child, source).to_string(),
            span: None,
        })
    } else {
        Some(Parameter {
            plain: is_plain_parameter(child, source),
            label: type_text.to_string(),
            span: ty.map(|n| n.byte_range()),
        })
    }
}

fn is_parameter_declaration(child: Node<'_>) -> bool {
    matches!(
        child.kind(),
        "parameter_declaration"
            | "optional_parameter_declaration"
            | "variadic_parameter_declaration"
    )
}

fn is_pure_virtual_member(node: Node<'_>, source: &str) -> bool {
    if has_pure_virtual_clause(node) {
        return true;
    }
    if find_function_declarator(node).is_none() {
        return false;
    }
    default_value_is_zero(node, source)
}

fn has_pure_virtual_clause(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "pure_virtual_clause");
    found
}

fn default_value_is_zero(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children_by_field_name("default_value", &mut cursor)
        .any(|child| node_text(child, source).trim() == "0");
    found
}

pub(crate) fn is_member_declaration(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_definition" | "declaration" | "field_declaration"
    )
}

pub(crate) fn find_base_clause(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|child| child.kind() == "base_class_clause");
    found
}

pub(crate) fn base_names<'a>(clause: Node<'a>, source: &str) -> Vec<(String, Node<'a>)> {
    let mut names = Vec::new();
    let mut cursor = clause.walk();
    for child in clause.named_children(&mut cursor) {
        if let Some(name) = base_name(child, source) {
            names.push((name, type_token(child)));
        }
    }
    names
}

/// The identifier in a declaration, a qualified name or a template use.
pub(crate) fn type_token(mut node: Node<'_>) -> Node<'_> {
    while let Some(name) = node.child_by_field_name("name") {
        node = name;
    }
    node
}

fn base_name(child: Node<'_>, source: &str) -> Option<String> {
    if child.kind() == "access_specifier" || child.kind() == "virtual" {
        return None;
    }
    let name = simple_type_name(child, source);
    if name.is_empty() || is_base_keyword(&name) {
        None
    } else {
        Some(name)
    }
}

fn is_base_keyword(name: &str) -> bool {
    matches!(name, "public" | "private" | "protected" | "virtual")
}

pub(crate) fn simple_type_name(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "type_identifier" | "identifier" | "namespace_identifier" => {
            node_text(node, source).to_string()
        }
        "qualified_identifier" => node_text(node, source).replace(' ', ""),
        "template_type" => template_type_name(node, source),
        _ => strip_template_args(node_text(node, source)),
    }
}

fn template_type_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|n| simple_type_name(n, source))
        .unwrap_or_else(|| {
            node_text(node, source)
                .split('<')
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })
}

fn strip_template_args(text: &str) -> String {
    let text = text.replace(' ', "");
    text.split('<').next().unwrap_or(&text).to_string()
}

pub(crate) fn type_kind(node: Node<'_>) -> TypeKind {
    match node.kind() {
        "struct_specifier" => TypeKind::Struct,
        "union_specifier" => TypeKind::Union,
        "enum_specifier" => TypeKind::Enum,
        _ => TypeKind::Class,
    }
}

pub(crate) fn type_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|n| simple_type_name(n, source))
        .unwrap_or_default()
}

pub(crate) fn is_type_specifier(kind: &str) -> bool {
    matches!(
        kind,
        "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier"
    )
}

pub(crate) fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}
