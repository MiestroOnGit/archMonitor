//! Code of a test that is never run, or whose failures nobody sees. An assertion there
//! rules nothing out.

use super::assertions::{assertion_at, callee_text, CALL_KINDS};
use super::compact;
use super::names::last_name;
use crate::ts::node_text;
use tree_sitter::Node;

/// Conditions that never hold, without spaces and brackets.
const NEVER: &[&str] = &["0", "False", "false"];

/// Types of errors that a failed assertion has, in one library or another.
const FAILURES: &[&str] = &[
    "AssertionError",
    "AssertionFailedError",
    "BaseException",
    "Error",
    "Exception",
    "Throwable",
    "XunitException",
];

/// Calls that pass a caught failure on.
const PASSES_ON: &[&str] = &["abort", "done", "exit", "fail", "reject"];

/// Whether the statements after this one are never run.
pub(super) fn leaves(statement: Node<'_>) -> bool {
    let is_return = |kind: &str| matches!(kind, "return_expression" | "return_statement");
    if statement.kind() != "expression_statement" {
        return is_return(statement.kind());
    }
    let inner = statement.named_child(0);
    inner.is_some_and(|inner| is_return(inner.kind()))
}

/// Whether `child` is the part of `parent` that a condition never enters, or that hands
/// its failures to a handler which ignores them.
pub(super) fn is_lost(parent: Node<'_>, child: Node<'_>, source: &str) -> bool {
    let is_body = |field| {
        let body = parent.child_by_field_name(field);
        body.is_some_and(|body| body.id() == child.id())
    };
    match parent.kind() {
        "if_expression" | "if_statement" => {
            // Kotlin names no field for it.
            let second = parent.named_child(1).map(|it| it.id());
            let is_entered = parent.child_by_field_name("consequence");
            let is_entered = is_entered.map(|it| it.id()).or(second) == Some(child.id());
            is_entered && never_holds(parent, source)
        }
        "while_expression" | "while_statement" => is_body("body") && never_holds(parent, source),
        "with_statement" => is_body("body") && suppresses(parent, source),
        "try_expression" | "try_statement" | "try_with_resources_statement" => {
            let is_first = parent.named_child(0).map(|it| it.id()) == Some(child.id());
            (is_first || is_body("body")) && !is_repeated(parent) && is_ignored(parent, source)
        }
        _ => false,
    }
}

fn never_holds(statement: Node<'_>, source: &str) -> bool {
    let condition = statement.child_by_field_name("condition");
    condition.is_some_and(|condition| {
        let text = compact(node_text(condition, source));
        NEVER.contains(&text.trim_matches(['(', ')']))
    })
}

/// `with contextlib.suppress(Exception):`
fn suppresses(statement: Node<'_>, source: &str) -> bool {
    let items = statement.named_child(0);
    items.is_some_and(|items| {
        let text = node_text(items, source);
        text.contains("suppress(") && names_a_failure(text)
    })
}

/// A test that tries again until something holds ignores all failures but the last.
fn is_repeated(statement: Node<'_>) -> bool {
    let mut around = statement.parent();
    while let Some(node) = around {
        let kind = node.kind();
        if kind.starts_with("for") || kind.starts_with("while") || kind == "loop_expression" {
            return true;
        }
        if kind.contains("function") || kind.contains("method") {
            return false;
        }
        around = node.parent();
    }
    false
}

/// Whether a handler of this `try` catches failed assertions and does nothing about them.
fn is_ignored(statement: Node<'_>, source: &str) -> bool {
    let mut cursor = statement.walk();
    let is_handler = |kind: &str| matches!(kind, "catch_block" | "catch_clause" | "except_clause");
    let mut handlers = statement
        .named_children(&mut cursor)
        .filter(|it| is_handler(it.kind()));
    let first = handlers.find(|handler| catches_failures(*handler, source));
    first.is_some_and(|handler| !passes_on(handler, source))
}

fn catches_failures(handler: Node<'_>, source: &str) -> bool {
    let body = handler
        .child_by_field_name("body")
        .or_else(|| handler.named_child(handler.named_child_count().checked_sub(1)? as u32));
    let start = body.map_or(handler.end_byte(), |body| body.start_byte());
    let head = &source[handler.start_byte()..start];
    let mut cursor = handler.walk();
    let is_java = handler
        .named_children(&mut cursor)
        .any(|it| it.kind() == "catch_formal_parameter");
    if is_java || handler.kind() == "catch_block" {
        // A failed assertion of the JVM is an error, which `Exception` does not cover.
        return names_a_failure(&head.replace("Exception", ""));
    }
    let is_typed =
        handler.kind() == "except_clause" || handler.child_by_field_name("parameters").is_some();
    let is_csharp = head.contains("Exception");
    let catches_all = compact(head) == "except:" || head.contains("...");
    catches_all || (!is_typed && !is_csharp) || names_a_failure(head)
}

fn names_a_failure(text: &str) -> bool {
    let mut words = text.split(|ch: char| !ch.is_alphanumeric() && ch != '_');
    words.any(|word| FAILURES.contains(&word))
}

/// Whether a handler fails the test after all, or keeps the error for a later look.
fn passes_on(node: Node<'_>, source: &str) -> bool {
    let kind = node.kind();
    let raises = kind.starts_with("raise") || kind.starts_with("throw");
    let keeps = kind.starts_with("assignment") || kind.ends_with("assignment");
    let is_call = CALL_KINDS.contains(&kind);
    if raises || keeps || assertion_at(node, source).is_some() {
        return true;
    }
    if is_call {
        let callee = callee_text(node, source);
        if last_name(&callee).is_some_and(|name| PASSES_ON.contains(&name)) {
            return true;
        }
    }
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| passes_on(child, source));
    found
}
