//! The types and functions around a function.

use super::{assigned_name, function_name};
use crate::ts::node_text;
use std::borrow::Cow;
use tree_sitter::Node;

/// Parts of the node kinds that declare something with functions in it.
const CONTAINERS: &[&str] = &[
    "class",
    "enum",
    "impl_item",
    "interface",
    "mod_item",
    "module",
    "namespace",
    "object_declaration",
    "record",
    "struct",
    "trait",
    "union",
];

#[derive(Clone, Default)]
pub(crate) struct Scope {
    names: Vec<String>,
    pub(super) in_function: bool,
}

impl Scope {
    /// The scope of the children of `node`, if it is another one.
    pub(crate) fn inside(&self, node: Node<'_>, source: &str, is_function: bool) -> Option<Self> {
        let name = if is_function {
            function_name(node, source)
        } else {
            container_name(node, source)?
        };
        let mut inner = self.clone();
        inner.names.extend(owners(node, source, is_function));
        inner.names.push(name);
        inner.in_function |= is_function;
        Some(inner)
    }

    /// The scope inside of `describe("shop", …)`.
    pub(super) fn with(&self, name: &str) -> Self {
        let mut inner = self.clone();
        inner.names.push(name.to_string());
        inner
    }

    /// The scope as one name, without functions that have none.
    pub(super) fn path(&self) -> Option<String> {
        let names = self.names.iter().map(String::as_str);
        let names: Vec<&str> = names.filter(|name| *name != "<anonymous>").collect();
        (!names.is_empty()).then(|| names.join("."))
    }

    /// The scope as one name, for the function at `node`.
    pub(crate) fn path_for(&self, node: Node<'_>, source: &str, separator: &str) -> Option<String> {
        let mut names = self.names.clone();
        names.extend(owners(node, source, true));
        (!names.is_empty()).then(|| names.join(separator))
    }
}

fn container_name(node: Node<'_>, source: &str) -> Option<String> {
    // An object in JavaScript, whose methods have the name of its variable.
    if node.kind() == "object" {
        return assigned_name(node, source);
    }
    if node.kind() == "companion_object" {
        let name = node.child_by_field_name("name");
        return Some(name.map_or_else(|| "Companion".into(), |name| words(name, source)));
    }
    if !CONTAINERS.iter().any(|part| node.kind().contains(part)) {
        return None;
    }
    let name = node.child_by_field_name("name");
    let Some(implementor) = node.child_by_field_name("type") else {
        let name = name.map(|name| words(name, source));
        return name.or_else(|| assigned_name(node, source));
    };
    // A Rust type may implement several traits with a method of the same name.
    let implementor = words(implementor, source);
    Some(match node.child_by_field_name("trait") {
        Some(contract) => format!("{implementor}({})", words(contract, source)),
        None => implementor,
    })
}

/// What a function outside of its type names around itself, from the outside in: the
/// receiver in Go and Kotlin, `Shop` of `Shop::add` in C++, the interface that a C#
/// method implements, and the call that a JavaScript callback is for.
pub(crate) fn owners(node: Node<'_>, source: &str, is_function: bool) -> Vec<String> {
    if let Some(receiver) = node.child_by_field_name("receiver") {
        let parameter = receiver.named_child(0);
        let owner = parameter.map(|it| it.child_by_field_name("type").unwrap_or(it));
        let name = |owner| words(owner, source).trim_start_matches('*').to_string();
        return owner.map(name).into_iter().collect();
    }
    if let Some(declarator) = node.child_by_field_name("declarator") {
        return qualifiers(declarator, source);
    }
    let owner = if is_function {
        receiver_type(node)
            .map(|it| words(it, source))
            .or_else(|| call_around(node, source))
    } else {
        None
    };
    owner.into_iter().collect()
}

/// `ns` and `Shop` of `ns::Shop::add`.
fn qualifiers(mut declarator: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    loop {
        let next = if declarator.kind() == "qualified_identifier" {
            let scope = declarator.child_by_field_name("scope");
            names.extend(scope.map(|scope| words(scope, source)));
            declarator.child_by_field_name("name")
        } else {
            // The declarator behind a `&` has no field name.
            let inner = declarator.child_by_field_name("declarator");
            let is_reference = declarator.kind() == "reference_declarator";
            inner.or_else(|| declarator.named_child(0).filter(|_| is_reference))
        };
        match next {
            Some(next) => declarator = next,
            None => return names,
        }
    }
}

/// `Shop` of `fun Shop.add()` in Kotlin, and `Cart` of `void Cart.Add()` in C#.
fn receiver_type(function: Node<'_>) -> Option<Node<'_>> {
    let before = function.child_by_field_name("name")?.prev_named_sibling()?;
    let is_receiver = match before.kind() {
        "explicit_interface_specifier" => true,
        kind => function.kind() == "function_declaration" && kind.ends_with("_type"),
    };
    is_receiver.then_some(before)
}

/// The call that an unnamed function is an argument of, with the string that says what
/// it is for: `it("adds")` or `app.get("/users")`.
fn call_around(function: Node<'_>, source: &str) -> Option<String> {
    let arguments = function.parent().filter(|it| it.kind() == "arguments")?;
    let callee = arguments.parent()?.child_by_field_name("function")?;
    let first = arguments.named_child(0)?;
    let is_plain = match first.kind() {
        "string" => true,
        // One with code in it changes with that code.
        "template_string" => first
            .named_children(&mut first.walk())
            .all(|part| part.kind() != "template_substitution"),
        _ => false,
    };
    let label = node_text(first, source);
    if !is_plain || label.contains('\n') {
        return None;
    }
    let label = paired(label.trim_matches(['"', '\'', '`']));
    Some(format!("{}({label})", callee_name(callee, source)))
}

/// The label without its brackets if one has no partner, so that the end of the label
/// stays clear.
pub(crate) fn paired(label: &str) -> Cow<'_, str> {
    const BRACKETS: [char; 4] = ['(', ')', '<', '>'];
    let mut open = Vec::new();
    let mut brackets = label.chars().filter(|ch| BRACKETS.contains(ch));
    let is_paired = brackets.all(|ch| match ch {
        '(' | '<' => {
            open.push(ch);
            true
        }
        ')' => open.pop() == Some('('),
        _ => open.pop() == Some('<'),
    });
    if is_paired && open.is_empty() {
        Cow::Borrowed(label)
    } else {
        Cow::Owned(label.replace(BRACKETS, ""))
    }
}

/// `app.get` of `app.get(…)`, but only `on` of `stream.on(…).on(…)` and `test.each` of
/// `test.each([…])(…)`, because the rest is other code.
fn callee_name(callee: Node<'_>, source: &str) -> String {
    let object = callee.child_by_field_name("object");
    if let Some(property) = callee.child_by_field_name("property") {
        let property = words(property, source);
        return match object.filter(|it| is_name(*it)) {
            Some(object) => format!("{}.{property}", words(object, source)),
            None => property,
        };
    }
    match callee.child_by_field_name("function") {
        Some(inner) => callee_name(inner, source),
        None if is_name(callee) => words(callee, source),
        None => String::new(),
    }
}

/// Whether the node is `a`, `this`, or `a.b`.
fn is_name(node: Node<'_>) -> bool {
    match node.child_by_field_name("object") {
        Some(object) => node.kind() == "member_expression" && is_name(object),
        None => matches!(node.kind(), "identifier" | "this" | "super"),
    }
}

/// The text without line breaks and spaces, so that formatting does not matter.
fn words(node: Node<'_>, source: &str) -> String {
    node_text(node, source).split_whitespace().collect()
}
