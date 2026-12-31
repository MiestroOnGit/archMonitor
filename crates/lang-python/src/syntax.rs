use extract_common::{node_text, walk_named};
use std::collections::HashMap;
use tree_sitter::Node;

pub(crate) fn definition_node(node: Node<'_>) -> Node<'_> {
    if node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    }
}

pub(crate) fn function_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|name| node_text(name, source).to_string())
        .unwrap_or_default()
}

/// The decorators of a definition, without `@` and arguments.
pub(crate) fn decorator_names(node: Node<'_>, source: &str) -> Vec<String> {
    let decorators = decorators(node, source).into_iter();
    decorators.map(|(name, _)| name).collect()
}

/// The decorators of a definition, by name without arguments.
pub(crate) fn decorators<'a>(node: Node<'a>, source: &str) -> Vec<(String, Node<'a>)> {
    let mut cursor = node.walk();
    let decorators = node
        .named_children(&mut cursor)
        .filter(|child| node.kind() == "decorated_definition" && child.kind() == "decorator");
    decorators
        .filter_map(|decorator| decorator.named_child(0))
        .map(|decorator| (base_text(decorator, source), decorator))
        .collect()
}

/// The value of `name=value` in the arguments of a call.
pub(crate) fn keyword_argument<'a>(call: Node<'a>, name: &str, source: &str) -> Option<Node<'a>> {
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let found = arguments.named_children(&mut cursor).find(|argument| {
        argument
            .child_by_field_name("name")
            .is_some_and(|it| node_text(it, source) == name)
    });
    found?.child_by_field_name("value")
}

pub(crate) fn is_property_decorator(name: &str) -> bool {
    // `@name.setter` belongs to a property, too.
    let last = name.rsplit('.').next().unwrap_or(name);
    last.ends_with("property") || matches!(last, "setter" | "getter" | "deleter")
}

/// The names that `x = 1`, `x: int`, `x, y = pair`, or `x = y = 1` gives a class.
pub(crate) fn attribute_names(statement: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut next = statement.named_child(0);
    while let Some(assignment) = next.filter(|node| node.kind() == "assignment") {
        let left = assignment.child_by_field_name("left");
        names.extend(
            left.map(|left| identifiers(left, source))
                .into_iter()
                .flatten(),
        );
        next = assignment.child_by_field_name("right");
    }
    names
}

fn identifiers(node: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    walk_named(node, &mut |node| {
        if node.kind() == "identifier" {
            names.push(node_text(node, source).to_string());
        }
    });
    names
}

/// `Port` and the names in `Port.register(Adapter)`.
pub(crate) fn registration(call: Node<'_>, source: &str) -> Option<(Base, Vec<Base>)> {
    let function = call.child_by_field_name("function")?;
    let contract = Base {
        name: base_text(function, source)
            .strip_suffix(".register")?
            .to_string(),
        token: function
            .child_by_field_name("object")
            .and_then(base_token)
            .map(|n| n.byte_range()),
    };
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let names = arguments
        .named_children(&mut cursor)
        .filter(|child| matches!(child.kind(), "identifier" | "attribute"))
        .map(|child| Base {
            name: node_text(child, source).to_string(),
            token: base_token(child).map(|n| n.byte_range()),
        })
        .collect();
    Some((contract, names))
}

pub(crate) fn parameter_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(node, source).to_string()),
        "default_parameter" | "typed_default_parameter" => node
            .child_by_field_name("name")
            .map(|name| node_text(name, source).to_string()),
        "typed_parameter" => typed_parameter_name(node, source),
        "list_splat_pattern" | "dictionary_splat_pattern" => splat_name(node, source),
        _ => None,
    }
}

fn typed_parameter_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "identifier" {
            return Some(node_text(child, source).to_string());
        }
        if child.kind() == "list_splat_pattern" || child.kind() == "dictionary_splat_pattern" {
            return splat_name(child, source);
        }
    }
    None
}

fn splat_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let name = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "identifier")
        .map(|child| node_text(child, source).to_string());
    name
}

pub(crate) struct Base {
    pub(crate) name: String,
    pub(crate) token: Option<std::ops::Range<usize>>,
}

pub(crate) fn collect_bases(
    supers: Node<'_>,
    source: &str,
    bases: &mut Vec<Base>,
    metaclass_contract: &mut bool,
) {
    let mut cursor = supers.walk();
    for child in supers.named_children(&mut cursor) {
        if child.kind() == "keyword_argument" {
            record_metaclass(child, source, metaclass_contract);
            continue;
        }
        let text = base_text(child, source);
        if !text.is_empty() {
            bases.push(Base {
                name: text,
                token: base_token(child).map(|token| token.byte_range()),
            });
        }
    }
}

/// Only `Port` refers to a class in `model.Port[T]`. A call can return any class.
pub(crate) fn base_token(base: Node<'_>) -> Option<Node<'_>> {
    match base.kind() {
        "identifier" => Some(base),
        "attribute" => base.child_by_field_name("attribute"),
        "subscript" => base_token(base.child_by_field_name("value")?),
        _ => None,
    }
}

fn record_metaclass(child: Node<'_>, source: &str, metaclass_contract: &mut bool) {
    let name = child
        .child_by_field_name("name")
        .map(|n| node_text(n, source))
        .unwrap_or("");
    if name != "metaclass" {
        return;
    }
    let Some(value) = child.child_by_field_name("value") else {
        return;
    };
    if is_abcmeta_name(&base_text(value, source)) {
        *metaclass_contract = true;
    }
}

fn base_text(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "attribute" | "dotted_name" => node_text(node, source).to_string(),
        "subscript" => node
            .child_by_field_name("value")
            .map(|value| base_text(value, source))
            .unwrap_or_else(|| node_text(node, source).to_string()),
        "call" => node
            .child_by_field_name("function")
            .map(|func| base_text(func, source))
            .unwrap_or_default(),
        _ => node_text(node, source).to_string(),
    }
}

fn is_abcmeta_name(name: &str) -> bool {
    matches!(name, "ABCMeta" | "abc.ABCMeta" | "typing.ABCMeta") || name.ends_with(".ABCMeta")
}

/// `ABC` or `Protocol`. A class below `ABCMeta` is a metaclass, not a contract.
pub(crate) fn is_contract_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    let resolved = resolve_alias(base, aliases);
    let is_abc = |name: &str| name == "ABC" || name.ends_with(".ABC");
    is_protocol_name(&resolved) || is_abc(&resolved) || is_abc(base)
}

pub(crate) fn is_protocol_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    is_protocol_name(&resolve_alias(base, aliases))
}

/// `typing.Protocol`, also through a module of the project that passes it on. The
/// network protocols of asyncio and Twisted are ordinary classes.
fn is_protocol_name(name: &str) -> bool {
    let is_network = ["asyncio.", "twisted."]
        .iter()
        .any(|library| name.starts_with(library));
    !is_network && (name == "Protocol" || name.ends_with(".Protocol"))
}

pub(crate) fn resolve_alias(name: &str, aliases: &HashMap<String, String>) -> String {
    if let Some(mapped) = aliases.get(name) {
        return mapped.clone();
    }
    if let Some((head, tail)) = name.split_once('.') {
        if let Some(mapped) = aliases.get(head) {
            return format!("{mapped}.{tail}");
        }
    }
    name.to_string()
}

pub(crate) fn import_name_and_alias(node: Node<'_>, source: &str) -> (String, String) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_else(|| name.clone());
        (name, alias)
    } else {
        let name = node_text(node, source).to_string();
        let alias = name.split('.').next().unwrap_or(&name).to_string();
        (name, alias)
    }
}

pub(crate) fn parse_from_module(node: Node<'_>, source: &str) -> (usize, String) {
    if node.kind() == "relative_import" {
        let text = node_text(node, source);
        let level = text.chars().take_while(|ch| *ch == '.').count();
        let module = text.trim_start_matches('.').to_string();
        (level, module)
    } else {
        (0, node_text(node, source).to_string())
    }
}

pub(crate) fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}
