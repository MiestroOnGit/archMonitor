//! Import, export, and require collection for the TypeScript frontend.

use crate::pending::{ImportBinding, PendingFacts, WalkCtx};
use crate::syntax::{children, line_of, named_children};
use extract_common::ecma::{unquote, PendingImport};
use extract_common::node_text;
use tree_sitter::Node;

pub(crate) fn collect_import_statement(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(source_node) = node.child_by_field_name("source") {
        let specifier = push_import(ctx, source_node, source, is_type_only(node), pending);
        collect_import_bindings(node, source, ctx, &specifier, pending);
    }
    for child in named_children(node) {
        collect_require_clause(child, source, ctx, is_type_only(node), pending);
    }
}

pub(crate) fn collect_export_source(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(source_node) = node.child_by_field_name("source") {
        push_import(ctx, source_node, source, is_type_only(node), pending);
    }
}

/// `import type { A }`, `export type { A }`, and `import { type A }`.
fn is_type_only(statement: Node<'_>) -> bool {
    has_type_keyword(statement) || names_only_types(statement)
}

fn has_type_keyword(node: Node<'_>) -> bool {
    let mut tokens = children(node).into_iter();
    tokens.any(|token| !token.is_named() && token.kind() == "type")
}

/// Whether each name in the braces has its own `type`, and nothing is outside
/// the braces, as in `import app, { type A }`.
fn names_only_types(statement: Node<'_>) -> bool {
    let is_specifier = |node: &Node<'_>| {
        matches!(
            node.kind(),
            "import_specifier" | "export_specifier" | "identifier" | "namespace_import"
        )
    };
    let clauses = named_children(statement).into_iter();
    let clauses = clauses.filter(|it| matches!(it.kind(), "import_clause" | "export_clause"));
    let parts = clauses.flat_map(named_children);
    let names: Vec<_> = parts
        .flat_map(|part| match part.kind() {
            "named_imports" => named_children(part),
            _ => vec![part],
        })
        .filter(is_specifier)
        .collect();
    !names.is_empty() && names.into_iter().all(has_type_keyword)
}

pub(crate) fn collect_call_import(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let Some(function) = node.child_by_field_name("function") else {
        return;
    };
    if !is_runtime_import(function, source) {
        return;
    }
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return;
    };
    if let Some(first) = first_argument(arguments) {
        if first.kind() == "string" {
            push_import(ctx, first, source, false, pending);
        }
    }
}

/// A comment may stand before the argument, as in
/// `import(/* webpackChunkName: "about" */ './About')`.
fn first_argument(arguments: Node<'_>) -> Option<Node<'_>> {
    let mut arguments = named_children(arguments).into_iter();
    arguments.find(|argument| argument.kind() != "comment")
}

pub(crate) fn collect_import_require(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(source_node) = node.child_by_field_name("source") {
        push_import(ctx, source_node, source, false, pending);
    }
}

fn is_runtime_import(function: Node<'_>, source: &str) -> bool {
    let is_require = function.kind() == "identifier" && node_text(function, source) == "require";
    let is_dynamic_import = function.kind() == "import";
    is_require || is_dynamic_import
}

fn collect_require_clause(
    child: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    type_only: bool,
    pending: &mut PendingFacts,
) {
    if child.kind() != "import_require_clause" {
        return;
    }
    let Some(source_node) = child.child_by_field_name("source") else {
        return;
    };
    let specifier = push_import(ctx, source_node, source, type_only, pending);
    push_require_binding(child, source, ctx, specifier, pending);
}

fn push_require_binding(
    child: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: String,
    pending: &mut PendingFacts,
) {
    let Some(local) = child.named_child(0) else {
        return;
    };
    pending.bindings.push(ImportBinding {
        file: ctx.file.clone(),
        local_name: node_text(local, source).to_string(),
        specifier,
        imported_name: "default".into(),
    });
}

fn collect_import_bindings(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    for child in named_children(node) {
        if child.kind() != "import_clause" {
            continue;
        }
        collect_import_clause(child, source, ctx, specifier, pending);
    }
}

fn collect_import_clause(
    child: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    for item in named_children(child) {
        collect_import_clause_item(item, source, ctx, specifier, pending);
    }
}

fn collect_import_clause_item(
    item: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    match item.kind() {
        "identifier" => pending.bindings.push(ImportBinding {
            file: ctx.file.clone(),
            local_name: node_text(item, source).to_string(),
            specifier: specifier.to_string(),
            imported_name: node_text(item, source).to_string(),
        }),
        "named_imports" => collect_named_imports(item, source, ctx, specifier, pending),
        _ => {}
    }
}

fn collect_named_imports(
    item: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    for specifier_node in named_children(item) {
        push_named_import(specifier_node, source, ctx, specifier, pending);
    }
}

fn push_named_import(
    specifier_node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    if specifier_node.kind() != "import_specifier" {
        return;
    }
    let imported = specifier_node
        .child_by_field_name("name")
        .map(|name| unquote(node_text(name, source)))
        .unwrap_or_default();
    let local = specifier_node
        .child_by_field_name("alias")
        .map(|alias| node_text(alias, source).to_string())
        .unwrap_or_else(|| imported.clone());
    pending.bindings.push(ImportBinding {
        file: ctx.file.clone(),
        local_name: local,
        specifier: specifier.to_string(),
        imported_name: imported,
    });
}

fn push_import(
    ctx: &WalkCtx,
    source_node: Node<'_>,
    source: &str,
    type_only: bool,
    pending: &mut PendingFacts,
) -> String {
    let specifier = unquote(node_text(source_node, source));
    pending.imports.push(PendingImport {
        from_file: ctx.file.clone(),
        site: ctx.site(source_node.byte_range()),
        from_package: ctx.package_id.clone(),
        line: line_of(source_node),
        specifier: specifier.clone(),
        type_only,
    });
    specifier
}
