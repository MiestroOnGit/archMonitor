//! What the assertions of a test look like in each library, and what they rule out.

use super::names::{asserts, is_assertion_name, is_failure, names};
use super::strength::strength;
use super::{compact, shortened};
use crate::ts::node_text;
use archmonitor_plugin_api::AssertionFact;
use tree_sitter::Node;

pub(super) const CALL_KINDS: &[&str] = &[
    "call",
    "call_expression",
    "invocation_expression",
    "macro_invocation",
    "method_invocation",
];

/// The assertion that starts at `node`, with the outermost node of its chain, such as
/// `expect(total).toBe(3)`.
pub(super) fn assertion_at<'a>(node: Node<'a>, source: &str) -> Option<(Node<'a>, AssertionFact)> {
    let asserts = match node.kind() {
        "assert_statement" => true,
        "infix_expression" => infix_name(node, source).starts_with("should"),
        // The grammar of Kotlin takes `assertFailsWith<Error> { … }` for a comparison.
        "binary_expression" => is_generic_call(node, source),
        // `expect(ok).to.be.true` ends in a property.
        "member_expression" => chain_asserts(node, source),
        kind if CALL_KINDS.contains(&kind) => chain_asserts(node, source),
        _ => false,
    };
    if !asserts {
        return None;
    }
    let text = compact(node_text(
        condition_of(node, source).unwrap_or(node),
        source,
    ));
    let fact = AssertionFact {
        line: node.start_position().row as u32 + 1,
        strength: strength(&text),
        text: shortened(text),
    };
    Some((node, fact))
}

/// Whether there is an assertion at or below `node`.
pub(super) fn asserts_inside(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    assertion_at(node, source).is_some()
        || node
            .children(&mut cursor)
            .any(|child| asserts_inside(child, source))
}

/// `shouldBe` of `total shouldBe 3`.
fn infix_name<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    let name = node.named_child(1).filter(|name| name.child_count() == 0);
    name.map_or("", |name| node_text(name, source))
}

fn is_generic_call(node: Node<'_>, source: &str) -> bool {
    let text = node_text(node, source);
    let name = text.split('<').next().unwrap_or("");
    let ends_in_lambda =
        node.child_by_field_name("right").map(|right| right.kind()) == Some("lambda_literal");
    ends_in_lambda && is_assertion_name(name)
}

/// Whether one of the calls in `a(…).b(…).c(…)` asserts.
pub(super) fn chain_asserts(node: Node<'_>, source: &str) -> bool {
    let mut part = Some(node);
    while let Some(node) = part {
        if CALL_KINDS.contains(&node.kind()) && asserts(&callee_text(node, source)) {
            return true;
        }
        part = inner_of_chain(node);
    }
    false
}

/// What stands before the last name of a call or a member.
fn inner_of_chain(node: Node<'_>) -> Option<Node<'_>> {
    let field = |name| node.child_by_field_name(name);
    field("function")
        .or_else(|| field("object"))
        .or_else(|| field("expression"))
        .or_else(|| field("operand"))
        .or_else(|| field("value"))
        .or_else(|| field("argument"))
        .or_else(|| {
            let is_kotlin = matches!(node.kind(), "call_expression" | "navigation_expression");
            node.named_child(0).filter(|_| is_kotlin)
        })
}

/// The function that is called, as written, without spaces. A macro keeps its `!`.
pub(super) fn callee_text(call: Node<'_>, source: &str) -> String {
    let text = |node| compact(node_text(node, source));
    if let Some(name) = call.child_by_field_name("macro") {
        return format!("{}!", text(name));
    }
    if let Some(name) = call.child_by_field_name("name") {
        return match call.child_by_field_name("object") {
            Some(object) => format!("{}.{}", text(object), text(name)),
            None => text(name),
        };
    }
    let function = call.child_by_field_name("function");
    function
        .or_else(|| call.named_child(0))
        .map(text)
        .unwrap_or_default()
}

/// `Total` of `new Total(3)` and of `new sums.Total<Row>()`.
pub(super) fn created_type<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    let field = match node.kind() {
        "new_expression" => node.child_by_field_name("constructor"),
        "object_creation_expression" => None,
        _ => return None,
    };
    let name = field.or_else(|| node.child_by_field_name("type"))?;
    let text = node_text(name, source).split('<').next()?;
    let last = text.rsplit(|ch: char| !ch.is_alphanumeric() && ch != '_');
    last.map(str::trim).find(|part| !part.is_empty())
}

/// The condition of the `if` around a call that only fails, as in Go.
fn condition_of<'a>(call: Node<'a>, source: &str) -> Option<Node<'a>> {
    let callee = callee_text(call, source);
    let fails = matches!(callee.as_str(), "panic!" | "unreachable!")
        || names(&callee)
            .collect::<Vec<_>>()
            .split_last()
            .is_some_and(|(last, before)| is_failure(last, before));
    let mut around = call.parent().filter(|_| fails)?;
    for _ in 0..4 {
        let condition = around.child_by_field_name("condition");
        // `if t != nil` only asks whether there is a test to fail.
        if condition.is_some_and(|it| compact(node_text(it, source)) != "t!=nil") {
            return condition;
        }
        around = around.parent()?;
    }
    None
}
