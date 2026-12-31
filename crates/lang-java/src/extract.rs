use crate::imports::collect_imports;
use crate::injections::Injections;
use crate::packages::ensure_package_chain;
use crate::syntax::{
    declaration_name, has_modifier, is_data_type, is_function_boundary, is_functional_interface,
    is_type_declaration, line_of, named_children, package_name, qualify,
};
use crate::Pending;
use archmonitor_plugin_api::{
    slash_path, LanguageFacts, LanguageId, PackageId, Site, SourceFile, SourceLinks, TypeFact,
    TypeId, TypeKind,
};
use std::path::PathBuf;
use tree_sitter::{Node, Tree};

struct TypeFrame {
    id: TypeId,
    qualified_name: String,
    kind: TypeKind,
}

struct CollectCtx<'a> {
    links: Option<&'a dyn SourceLinks>,
    package: String,
    package_id: PackageId,
    file: PathBuf,
    source: &'a str,
    pending: &'a mut Pending,
    types: Vec<TypeFrame>,
    in_function: bool,
}

pub fn collect_file(
    links: Option<&dyn SourceLinks>,
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
    pending: &mut Pending,
) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let package = package_name(root, source);
    let relative = file.relative_path.clone();
    ensure_package_chain(facts, &package, &relative);

    let package_id = PackageId::new(&LanguageId::java(), &package);
    collect_imports(root, source, &package_id, &relative, pending);

    let mut ctx = CollectCtx {
        links,
        package,
        package_id,
        file: relative,
        source,
        pending,
        types: Vec::new(),
        in_function: false,
    };
    visit_node(root, &mut ctx, facts);
}

fn visit_node(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    if node.is_error() {
        visit_children(node, ctx, facts);
        return;
    }

    if is_type_declaration(node.kind()) {
        visit_type_declaration(node, ctx, facts);
        return;
    }

    if node.kind() == "object_creation_expression" {
        visit_anonymous_class(node, ctx, facts);
        return;
    }

    if node.kind() == "enum_constant" {
        visit_enum_constant(node, ctx, facts);
        return;
    }

    let entered_function = is_function_boundary(node.kind());
    let previous = ctx.in_function;
    if entered_function {
        ctx.in_function = true;
    }
    visit_children(node, ctx, facts);
    ctx.in_function = previous;
}

fn visit_children(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    for child in named_children(node) {
        visit_node(child, ctx, facts);
    }
}

fn visit_type_declaration(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let Some(name) = declaration_name(node, ctx.source) else {
        visit_children(node, ctx, facts);
        return;
    };

    let fact = named_type_fact(node, name, ctx);
    let id = fact.id.clone();
    if let Some(token) = node.child_by_field_name("name") {
        let site = Site::new(&ctx.file, token.byte_range());
        ctx.pending
            .declarations
            .insert(site.clone(), facts.types.len());
        if is_data_type(node, ctx.source) {
            if ctx.links.is_some() {
                facts.sites.data.insert(site.clone());
            }
            ctx.pending.data_types.declare_at(name, Vec::new(), site);
        }
    }
    facts.types.push(fact.clone());
    Injections {
        links: ctx.links,
        source: ctx.source,
        file: &ctx.file,
        type_id: &id,
        facts,
        sites: &mut ctx.pending.injections,
    }
    .collect(node);

    ctx.types.push(TypeFrame {
        id,
        qualified_name: fact.qualified_name,
        kind: fact.kind,
    });
    let previous_function = ctx.in_function;
    // Nested members of this type are not local unless they appear in a method.
    ctx.in_function = false;
    if let Some(body) = node.child_by_field_name("body") {
        visit_children(body, ctx, facts);
    }
    ctx.in_function = previous_function;
    ctx.types.pop();
}

fn named_type_fact(node: Node<'_>, name: &str, ctx: &CollectCtx<'_>) -> TypeFact {
    let parent = ctx.types.last();
    let qualified_name = match parent {
        Some(frame) => format!("{}.{}", frame.qualified_name, name),
        None => qualify(&ctx.package, name),
    };
    let line = line_of(node);
    let id = TypeId::new(
        &LanguageId::java(),
        &slash_path(&ctx.file),
        &qualified_name,
        line,
    );
    let (kind, is_contract, is_concrete) = classify_type(node, ctx.source);
    let is_nested = parent.is_some() || ctx.in_function;
    TypeFact {
        id,
        name: name.to_string(),
        qualified_name,
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind,
        parent_type: parent.map(|frame| frame.id.clone()),
        is_contract,
        is_concrete,
        is_nested,
        nested_in_function: ctx.in_function,
        is_static_nested: is_static_nested(node, ctx, kind, is_nested, parent),
    }
}

fn is_static_nested(
    node: Node<'_>,
    ctx: &CollectCtx<'_>,
    kind: TypeKind,
    is_nested: bool,
    parent: Option<&TypeFrame>,
) -> bool {
    is_nested
        && !ctx.in_function
        && (has_modifier(node, ctx.source, "static")
            || matches!(kind, TypeKind::Interface | TypeKind::Enum)
            || node.kind() == "record_declaration"
            || node.kind() == "annotation_type_declaration"
            || parent.is_some_and(|frame| frame.kind == TypeKind::Interface))
}

fn visit_anonymous_class(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let children = named_children(node);
    let class_body = children
        .into_iter()
        .find(|child| child.kind() == "class_body");
    if let Some(body) = class_body {
        emit_anonymous(node, body, ctx, facts);
    } else {
        visit_children(node, ctx, facts);
    }
}

fn visit_enum_constant(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    if let Some(body) = node.child_by_field_name("body") {
        emit_anonymous(node, body, ctx, facts);
    } else {
        visit_children(node, ctx, facts);
    }
}

fn emit_anonymous(
    node: Node<'_>,
    body: Node<'_>,
    ctx: &mut CollectCtx<'_>,
    facts: &mut LanguageFacts,
) {
    let fact = anonymous_type_fact(node, ctx);
    let id = fact.id.clone();
    facts.types.push(fact.clone());
    Injections {
        links: ctx.links,
        source: ctx.source,
        file: &ctx.file,
        type_id: &id,
        facts,
        sites: &mut ctx.pending.injections,
    }
    .collect_body(body);

    ctx.types.push(TypeFrame {
        id,
        qualified_name: fact.qualified_name,
        kind: TypeKind::Class,
    });
    let previous_function = ctx.in_function;
    ctx.in_function = false;
    visit_children(body, ctx, facts);
    ctx.in_function = previous_function;
    ctx.types.pop();

    // Visit constructor arguments and the created type, but skip the class body
    // already walked above.
    for child in named_children(node) {
        if child.kind() != "class_body" {
            visit_node(child, ctx, facts);
        }
    }
}

fn anonymous_type_fact(node: Node<'_>, ctx: &CollectCtx<'_>) -> TypeFact {
    let parent = ctx.types.last();
    let line = line_of(node);
    let name = format!("$anon{line}");
    let qualified_name = match parent {
        Some(frame) => format!("{}.{}", frame.qualified_name, name),
        None => qualify(&ctx.package, &name),
    };
    let id = TypeId::new(
        &LanguageId::java(),
        &slash_path(&ctx.file),
        &qualified_name,
        line,
    );
    TypeFact {
        id,
        name,
        qualified_name,
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: TypeKind::Class,
        parent_type: parent.map(|frame| frame.id.clone()),
        is_contract: false,
        is_concrete: true,
        is_nested: true,
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    }
}

fn classify_type(node: Node<'_>, source: &str) -> (TypeKind, bool, bool) {
    match node.kind() {
        // The compiler and the runtime supply annotations, so no class of the
        // project implements an `@interface`.
        "annotation_type_declaration" => (TypeKind::Interface, false, false),
        "interface_declaration" => {
            let is_contract = !is_functional_interface(node, source);
            (TypeKind::Interface, is_contract, false)
        }
        "enum_declaration" => (TypeKind::Enum, false, true),
        "record_declaration" => (TypeKind::Class, false, true),
        _ => {
            if has_modifier(node, source, "abstract") {
                (TypeKind::AbstractClass, true, false)
            } else {
                (TypeKind::Class, false, true)
            }
        }
    }
}
