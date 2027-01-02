use crate::arity::metadata_segment;
use crate::imports::{add_global_usings, UsingDirective};
use crate::injections::Injections;
use crate::packages::ensure_package_chain;
use crate::syntax::{
    attribute_names, declaration_name, has_modifier, is_data_type, is_function_boundary,
    is_type_declaration, line_of, named_children, namespace_name, qualify, simple_name,
};
use crate::values::MemberNames;
use archmonitor_plugin_api::{
    slash_path, ExtractContext, LanguageFacts, LanguageId, PackageId, Site, SourceFile,
    SourceLinks, TypeFact, TypeId, TypeKind,
};
use extract_common::DataTypes;
use std::collections::HashMap;
use std::path::PathBuf;
use tree_sitter::{Node, Tree};

/// What the files declare for each other, besides the facts.
#[derive(Default)]
pub(crate) struct Declared {
    pub(crate) data_types: DataTypes,
    pub(crate) injections: Vec<Vec<Option<Site>>>,
    /// Declaration sites before partial types are merged.
    pub(crate) types: HashMap<Site, String>,
    pub(crate) members: MemberNames,
    pub(crate) global_usings: Vec<UsingDirective>,
}

struct TypeFrame {
    id: TypeId,
    qualified_name: String,
    /// The qualified name with the arity of each generic part.
    metadata_name: String,
}

struct CollectCtx<'a> {
    package: String,
    package_id: PackageId,
    file: PathBuf,
    source: &'a str,
    declared: &'a mut Declared,
    links: Option<&'a dyn SourceLinks>,
    types: Vec<TypeFrame>,
    in_function: bool,
}

pub(crate) fn collect_file(
    _cx: &ExtractContext,
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
    declared: &mut Declared,
    links: Option<&dyn SourceLinks>,
) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let relative = file.relative_path.clone();
    let namespaces = file_namespaces(root, source);
    for namespace in &namespaces {
        ensure_package_chain(facts, namespace, &relative);
    }
    if namespaces.is_empty() {
        ensure_package_chain(facts, "", &relative);
    }
    add_global_usings(root, source, &relative, &mut declared.global_usings);

    let mut ctx = CollectCtx {
        package: String::new(),
        package_id: PackageId::new(&LanguageId::csharp(), ""),
        file: relative,
        source,
        declared,
        links,
        types: Vec::new(),
        in_function: false,
    };
    visit_compilation_unit(root, &mut ctx, facts);
}

pub(crate) fn file_namespaces(root: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    collect_namespace_names(root, source, "", &mut names);
    names.sort();
    names.dedup();
    names
}

fn collect_namespace_names(node: Node<'_>, source: &str, parent: &str, out: &mut Vec<String>) {
    for child in named_children(node) {
        match child.kind() {
            "namespace_declaration" | "file_scoped_namespace_declaration" => {
                let name = join_namespace(parent, &namespace_name(child, source));
                if !name.is_empty() {
                    out.push(name.clone());
                }
                collect_namespace_names(child, source, &name, out);
            }
            "declaration_list" => collect_namespace_names(child, source, parent, out),
            _ => {}
        }
    }
}

/// A file-scoped namespace holds the members that follow it. After a syntax error
/// the parser may leave some of them behind it instead, so it stays in effect.
fn visit_compilation_unit(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    for child in named_children(node) {
        if child.kind() == "file_scoped_namespace_declaration" {
            apply_file_scoped_namespace(child, ctx);
            record_namespace(child, ctx, facts);
            visit_children(child, ctx, facts);
            continue;
        }
        if ctx.package.is_empty() && is_type_declaration(child.kind()) {
            record_namespace(child, ctx, facts);
        }
        visit_node(child, ctx, facts);
    }
}

fn record_namespace(node: Node<'_>, ctx: &CollectCtx<'_>, facts: &mut LanguageFacts) {
    if facts.namespaces.last().is_some_and(|prior| {
        prior.file == ctx.file && prior.name == ctx.package && ctx.package.is_empty()
    }) {
        return;
    }
    facts
        .namespaces
        .push(archmonitor_plugin_api::NamespaceFact {
            name: ctx.package.clone(),
            file: ctx.file.clone(),
            line: line_of(node),
        });
}

fn apply_file_scoped_namespace(node: Node<'_>, ctx: &mut CollectCtx<'_>) {
    ctx.package = namespace_name(node, ctx.source);
    ctx.package_id = PackageId::new(&LanguageId::csharp(), &ctx.package);
}

fn visit_node(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    if node.is_error() {
        visit_children(node, ctx, facts);
        return;
    }

    if node.kind() == "namespace_declaration" || node.kind() == "file_scoped_namespace_declaration"
    {
        visit_namespace(node, ctx, facts);
        return;
    }

    if is_type_declaration(node.kind()) {
        visit_type_declaration(node, ctx, facts);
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

fn visit_namespace(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let previous_package = ctx.package.clone();
    let previous_id = ctx.package_id.clone();
    ctx.package = join_namespace(&previous_package, &namespace_name(node, ctx.source));
    ctx.package_id = PackageId::new(&LanguageId::csharp(), &ctx.package);
    if let Some(body) = node.child_by_field_name("body") {
        // In nested namespace blocks, only the block that declares types
        // gives their namespace.
        let members = named_children(body);
        if members.is_empty() || members.iter().any(|n| is_type_declaration(n.kind())) {
            record_namespace(node, ctx, facts);
        }
        visit_children(body, ctx, facts);
    } else {
        visit_children(node, ctx, facts);
    }
    ctx.package = previous_package;
    ctx.package_id = previous_id;
}

fn visit_type_declaration(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let Some(name) = declaration_name(node, ctx.source) else {
        visit_children(node, ctx, facts);
        return;
    };

    let metadata_name = metadata_name_of(node, name, ctx);
    let fact = named_type_fact(node, name, &metadata_name, ctx);
    let id = fact.id.clone();
    facts.types.push(fact.clone());
    if let Some(token) = node.child_by_field_name("name") {
        let site = Site::new(&ctx.file, token.byte_range());
        ctx.declared
            .types
            .insert(site.clone(), metadata_name.clone());
        if is_data_type(node) {
            ctx.declared.data_types.declare_at(name, Vec::new(), site);
        }
    }
    ctx.declared.members.declare(node, name, ctx.source);
    Injections {
        links: ctx.links,
        source: ctx.source,
        file: &ctx.file,
        type_id: &id,
        facts,
        sites: &mut ctx.declared.injections,
    }
    .collect(node);

    ctx.types.push(TypeFrame {
        id,
        qualified_name: fact.qualified_name,
        metadata_name,
    });
    let previous_function = ctx.in_function;
    ctx.in_function = false;
    if let Some(body) = node.child_by_field_name("body") {
        visit_children(body, ctx, facts);
    }
    ctx.in_function = previous_function;
    ctx.types.pop();
}

fn metadata_name_of(node: Node<'_>, name: &str, ctx: &CollectCtx<'_>) -> String {
    let segment = metadata_segment(node, name);
    match ctx.types.last() {
        Some(frame) => format!("{}.{segment}", frame.metadata_name),
        None => qualify(&ctx.package, &segment),
    }
}

fn named_type_fact(
    node: Node<'_>,
    name: &str,
    metadata_name: &str,
    ctx: &CollectCtx<'_>,
) -> TypeFact {
    let parent = ctx.types.last();
    let qualified_name = match parent {
        Some(frame) => format!("{}.{}", frame.qualified_name, name),
        None => qualify(&ctx.package, name),
    };
    let line = line_of(node);
    let id = TypeId::new(
        &LanguageId::csharp(),
        &slash_path(&ctx.file),
        metadata_name,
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
        is_static_nested: is_nested && !ctx.in_function,
    }
}

fn classify_type(node: Node<'_>, source: &str) -> (TypeKind, bool, bool) {
    match node.kind() {
        "interface_declaration" => (TypeKind::Interface, !is_com_import(node, source), false),
        "enum_declaration" => (TypeKind::Enum, false, true),
        "struct_declaration" => (TypeKind::Struct, false, true),
        "record_declaration" if is_record_struct(node, source) => (TypeKind::Struct, false, true),
        _ => {
            if has_modifier(node, source, "abstract") {
                (TypeKind::AbstractClass, true, false)
            } else {
                (TypeKind::Class, false, true)
            }
        }
    }
}

/// COM implements such an interface. The project only calls it.
fn is_com_import(node: Node<'_>, source: &str) -> bool {
    attribute_names(node, source)
        .iter()
        .any(|name| matches!(simple_name(name), "ComImport" | "ComImportAttribute"))
}

fn is_record_struct(node: Node<'_>, source: &str) -> bool {
    crate::syntax::children(node)
        .into_iter()
        .any(|child| extract_common::node_text(child, source) == "struct")
}

fn join_namespace(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else if name.is_empty() {
        parent.to_string()
    } else {
        format!("{parent}.{name}")
    }
}
