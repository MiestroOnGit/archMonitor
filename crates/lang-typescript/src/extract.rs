//! Tree-sitter extraction of TypeScript packages, types, imports, and injection.

use crate::component::ScriptMap;
use crate::heritage::collect_heritage;
use crate::imports::{
    collect_call_import, collect_export_source, collect_import_require, collect_import_statement,
};
use crate::injections::{collect_injections, record_data_type};
use crate::literals::collect_typed_literal;
use crate::pending::{InterfaceShape, PendingFacts, WalkCtx};
use crate::syntax::{children, line_of, qualify, type_name};
use archmonitor_plugin_api::{
    slash_path, LanguageId, PackageId, SourceFile, SourceLinks, TypeFact, TypeId, TypeKind,
};
use extract_common::ecma::{package_name, parent_dir};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::{Node, Tree};

pub fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    language: &LanguageId,
    pending: &mut PendingFacts,
    links: Option<&dyn SourceLinks>,
    script: Option<&ScriptMap>,
) {
    let dir = parent_dir(&file.relative_path);
    let package_id = PackageId::new(language, &package_name(&dir));
    let ctx = WalkCtx {
        links,
        script,
        package_id,
        file: file.relative_path.clone(),
        name_prefix: String::new(),
        parent_type: None,
        in_function: false,
        in_namespace: false,
        is_ambient: is_declaration_file(&file.relative_path),
    };
    visit(
        tree.root_node(),
        file.contents.as_str(),
        language,
        &ctx,
        pending,
    );
}

fn visit(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    collect_typed_literal(node, source, language, ctx, pending);
    match node.kind() {
        "ambient_declaration" => {
            let mut next = ctx.clone();
            next.is_ambient = true;
            visit_children(node, source, language, &next, pending);
            return;
        }
        "class_declaration" | "abstract_class_declaration" | "class" => {
            if node.child_by_field_name("body").is_some() {
                emit_class(node, source, language, ctx, pending);
            }
            return;
        }
        "type_alias_declaration" => record_data_type(node, source, ctx, pending),
        "interface_declaration" => {
            record_data_type(node, source, ctx, pending);
            emit_interface(node, source, language, ctx, pending);
            return;
        }
        "enum_declaration" => {
            record_data_type(node, source, ctx, pending);
            emit_enum(node, source, language, ctx, pending);
            return;
        }
        "internal_module" | "module" => {
            visit_namespace(node, source, language, ctx, pending);
            return;
        }
        "function_declaration"
        | "generator_function_declaration"
        | "function_expression"
        | "generator_function"
        | "arrow_function"
        | "method_definition" => {
            visit_function(node, source, language, ctx, pending);
            return;
        }
        "comment" => extract_common::ecma::comment_imports(
            node,
            source,
            &ctx.file,
            &ctx.package_id,
            |span| ctx.site(span),
            &mut pending.imports,
        ),
        "import_statement" => {
            collect_import_statement(node, source, ctx, pending);
            return;
        }
        "export_statement" => collect_export_source(node, source, ctx, pending),
        "call_expression" => collect_call_import(node, source, ctx, pending),
        "import_require_clause" => collect_import_require(node, source, ctx, pending),
        _ => {}
    }
    visit_children(node, source, language, ctx, pending);
}

fn visit_children(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    for child in children(node) {
        visit(child, source, language, ctx, pending);
    }
}

fn visit_namespace(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let mut next = ctx.clone();
    if let Some(name) = node.child_by_field_name("name") {
        let ns = node_text(name, source).trim_matches('"').trim_matches('\'');
        next.name_prefix = qualify(&ctx.name_prefix, ns);
    }
    next.in_namespace = true;
    visit_children(node, source, language, &next, pending);
}

fn visit_function(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let mut next = ctx.clone();
    next.in_function = true;
    if let Some(name) = node.child_by_field_name("name") {
        next.name_prefix = qualify(&ctx.name_prefix, node_text(name, source));
    }
    visit_children(node, source, language, &next, pending);
}

fn emit_class(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let abstract_class = node.kind() == "abstract_class_declaration";
    let name = type_name(node, source);
    let line = line_of(node);
    let qualified = qualify(&ctx.name_prefix, &name);
    let id = TypeId::new(language, &slash_path(&ctx.file), &qualified, line);
    pending.types.push(class_fact(
        ctx,
        id.clone(),
        name,
        qualified.clone(),
        line,
        abstract_class,
    ));
    collect_heritage(node, source, &id, ctx, pending);
    collect_injections(node, source, &id, ctx, pending);
    visit_class_body(node, source, language, ctx, pending, id, qualified);
}

fn class_fact(
    ctx: &WalkCtx,
    id: TypeId,
    name: String,
    qualified: String,
    line: u32,
    abstract_class: bool,
) -> TypeFact {
    TypeFact {
        id,
        name,
        qualified_name: qualified,
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: if abstract_class {
            TypeKind::AbstractClass
        } else {
            TypeKind::Class
        },
        parent_type: ctx.parent_type.clone(),
        is_contract: abstract_class && !ctx.is_ambient,
        is_concrete: !abstract_class,
        is_nested: is_nested_type(ctx),
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    }
}

fn emit_interface(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let name = type_name(node, source);
    let line = line_of(node);
    let qualified = qualify(&ctx.name_prefix, &name);
    let id = TypeId::new(language, &slash_path(&ctx.file), &qualified, line);
    pending.types.push(TypeFact {
        id: id.clone(),
        name,
        qualified_name: qualified.clone(),
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: TypeKind::Interface,
        parent_type: ctx.parent_type.clone(),
        is_contract: true,
        is_concrete: false,
        is_nested: is_nested_type(ctx),
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
    let shape = InterfaceShape {
        has_method: has_method_signature(node),
        arity: node
            .child_by_field_name("type_parameters")
            .map_or(0, |args| args.named_child_count()),
        is_ambient: ctx.is_ambient,
    };
    pending.interfaces.insert(id.clone(), shape);
    collect_heritage(node, source, &id, ctx, pending);
    visit_interface_body(node, source, language, ctx, pending, id, qualified);
}

fn has_method_signature(interface: Node<'_>) -> bool {
    let body = interface.child_by_field_name("body");
    let members = body.map(children).unwrap_or_default();
    members.iter().any(|it| it.kind() == "method_signature")
}

fn emit_enum(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let name = type_name(node, source);
    let line = line_of(node);
    let qualified = qualify(&ctx.name_prefix, &name);
    pending.types.push(TypeFact {
        id: TypeId::new(language, &slash_path(&ctx.file), &qualified, line),
        name,
        qualified_name: qualified,
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: TypeKind::Enum,
        parent_type: ctx.parent_type.clone(),
        is_contract: false,
        is_concrete: false,
        is_nested: is_nested_type(ctx),
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
}

fn visit_class_body(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
    id: TypeId,
    qualified: String,
) {
    let mut next = nested_type_ctx(ctx, id, qualified);
    next.in_function = false;
    visit_children(node, source, language, &next, pending);
}

fn visit_interface_body(
    node: Node<'_>,
    source: &str,
    language: &LanguageId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
    id: TypeId,
    qualified: String,
) {
    let next = nested_type_ctx(ctx, id, qualified);
    visit_children(node, source, language, &next, pending);
}

fn nested_type_ctx<'a>(ctx: &WalkCtx<'a>, id: TypeId, qualified: String) -> WalkCtx<'a> {
    let mut next = ctx.clone();
    next.parent_type = Some(id);
    next.name_prefix = qualified;
    next
}

fn is_nested_type(ctx: &WalkCtx) -> bool {
    ctx.parent_type.is_some() || ctx.in_function || ctx.in_namespace
}

/// `env.d.ts`, `env.d.mts`, and `styles.d.css.ts` describe code that is elsewhere.
fn is_declaration_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| name.ends_with("ts") && name.contains(".d."))
}
