//! Object literals that code declares to be of a type: `const s: Store = { … }`.

use crate::heritage::type_ref;
use crate::pending::{PendingFacts, PendingImpl, WalkCtx};
use crate::syntax::{children, line_of, named_children};
use archmonitor_plugin_api::{slash_path, LanguageId, TypeId};
use tree_sitter::Node;

/// Record the literal that `node` gives a type, if any. It implements the type
/// without being a type of its own.
pub(crate) fn collect_typed_literal(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let Some((literal, ty)) = typed_literal(node) else {
        return;
    };
    let Some((contract_name, contract_site)) = type_ref(ty, source, ctx) else {
        return;
    };
    let line = line_of(literal);
    let name = format!("$object{}", literal.start_position().column);
    pending.implementations.push(PendingImpl {
        implementor: TypeId::new(language, &slash_path(&ctx.file), &name, line),
        contract_name,
        contract_site,
        file: ctx.file.clone(),
        line,
    });
}

fn typed_literal<'a>(node: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
    let (value, ty) = match node.kind() {
        "variable_declarator" | "public_field_definition" => (
            node.child_by_field_name("value")?,
            annotated_type(node, "type")?,
        ),
        // The compiler does not check `{} as Store`, so that implements nothing.
        "satisfies_expression" => {
            let parts = named_children(node);
            (*parts.first()?, *parts.get(1)?)
        }
        "return_statement" => (node.named_child(0)?, return_type(node.parent()?)?),
        "arrow_function" => (
            node.child_by_field_name("body")?,
            annotated_type(node, "return_type")?,
        ),
        _ => return None,
    };
    let is_named = matches!(
        ty.kind(),
        "type_identifier" | "nested_type_identifier" | "generic_type"
    );
    let literal = without_parentheses(value);
    (is_named && literal.kind() == "object").then_some((literal, ty))
}

/// The return type of the function around a statement.
fn return_type(mut node: Node<'_>) -> Option<Node<'_>> {
    while !node.kind().contains("function") && node.kind() != "method_definition" {
        node = node.parent()?;
    }
    annotated_type(node, "return_type")
}

fn annotated_type<'a>(node: Node<'a>, field: &str) -> Option<Node<'a>> {
    node.child_by_field_name(field)?.named_child(0)
}

fn without_parentheses(mut node: Node<'_>) -> Node<'_> {
    while node.kind() == "parenthesized_expression" {
        let Some(inner) = children(node).into_iter().find(|child| child.is_named()) else {
            break;
        };
        node = inner;
    }
    node
}
