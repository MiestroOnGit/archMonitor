//! Tree-sitter extraction of JavaScript packages, classes, imports, and injection.

use crate::paths::{package_name, parent_dir, unquote};
use archmonitor_plugin_api::{
    slash_path, InjectionFact, InjectionSite, LanguageId, PackageFact, PackageId, Site, SourceFile,
    TypeFact, TypeId, TypeKind,
};
use extract_common::{is_plain_literal, node_text};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Tree};

#[derive(Clone, Debug)]
pub struct PendingImport {
    pub site: Site,
    pub from_package: PackageId,
    pub line: u32,
    pub specifier: String,
}

#[derive(Default)]
pub struct PendingFacts {
    pub packages: BTreeMap<String, PackageFact>,
    pub types: Vec<TypeFact>,
    pub injections: Vec<InjectionFact>,
    pub imports: Vec<PendingImport>,
}

#[derive(Clone)]
struct WalkCtx {
    package_id: PackageId,
    file: PathBuf,
    name_prefix: String,
    parent_type: Option<TypeId>,
    in_function: bool,
}

pub fn collect_packages(
    files: &[SourceFile],
    language: &LanguageId,
) -> BTreeMap<String, PackageFact> {
    let mut packages = BTreeMap::new();
    for file in files {
        let dir = parent_dir(&file.relative_path);
        ensure_package_chain(&mut packages, language, &dir);
        if let Some(package) = packages.get_mut(&package_name(&dir)) {
            if !package.files.contains(&file.relative_path) {
                package.files.push(file.relative_path.clone());
            }
        }
    }
    packages
}

fn ensure_package_chain(
    packages: &mut BTreeMap<String, PackageFact>,
    language: &LanguageId,
    dir: &Path,
) {
    let mut current = dir.to_path_buf();
    loop {
        let name = package_name(&current);
        packages.entry(name.clone()).or_insert_with(|| {
            let parent = if name == "." {
                None
            } else {
                Some(PackageId::new(
                    language,
                    &package_name(&parent_dir(&current)),
                ))
            };
            PackageFact {
                id: PackageId::new(language, &name),
                name: name.clone(),
                language: language.clone(),
                path: if name == "." {
                    PathBuf::from(".")
                } else {
                    current.clone()
                },
                parent,
                files: Vec::new(),
            }
        });
        if name == "." {
            break;
        }
        current = parent_dir(&current);
    }
}

pub fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    language: &LanguageId,
    pending: &mut PendingFacts,
) {
    let dir = parent_dir(&file.relative_path);
    let package_id = PackageId::new(language, &package_name(&dir));
    let ctx = WalkCtx {
        package_id,
        file: file.relative_path.clone(),
        name_prefix: String::new(),
        parent_type: None,
        in_function: false,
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
    match node.kind() {
        "class_declaration" | "class" => {
            if node.child_by_field_name("body").is_some() {
                emit_class(node, source, language, ctx, pending);
            }
            return;
        }
        "function_declaration"
        | "generator_function_declaration"
        | "function_expression"
        | "generator_function"
        | "arrow_function"
        | "method_definition" => {
            if node.kind() == "method_definition" {
                maybe_constructor(node, source, ctx, pending);
            }
            let mut next = ctx.clone();
            next.in_function = true;
            if let Some(name) = node.child_by_field_name("name") {
                next.name_prefix = qualify(&ctx.name_prefix, node_text(name, source));
            }
            visit_children(node, source, language, &next, pending);
            return;
        }
        "import_statement" => {
            collect_import_statement(node, source, ctx, pending);
            return;
        }
        "export_statement" => collect_export_source(node, source, ctx, pending),
        "call_expression" => collect_call_import(node, source, ctx, pending),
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
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit(child, source, language, ctx, pending);
    }
}

fn emit_class(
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
    let nested = ctx.parent_type.is_some() || ctx.in_function;
    pending.types.push(TypeFact {
        id: id.clone(),
        name,
        qualified_name: qualified.clone(),
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: TypeKind::Class,
        parent_type: ctx.parent_type.clone(),
        is_contract: false,
        is_concrete: true,
        is_nested: nested,
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
    let mut next = ctx.clone();
    next.parent_type = Some(id);
    next.name_prefix = qualified;
    next.in_function = false;
    visit_children(node, source, language, &next, pending);
}

fn maybe_constructor(node: Node<'_>, source: &str, ctx: &WalkCtx, pending: &mut PendingFacts) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    if node_text(name_node, source) != "constructor" {
        return;
    }
    let Some(type_id) = ctx.parent_type.clone() else {
        return;
    };
    let params = node
        .child_by_field_name("parameters")
        .map(|parameters| constructor_params(parameters, source))
        .unwrap_or_default();
    pending.injections.push(InjectionFact {
        type_id,
        site: InjectionSite::Constructor,
        collaborator_count: params.len() as u32,
        collaborators: params,
        file: ctx.file.clone(),
        line: line_of(node),
    });
}

/// A parameter without a type may be a collaborator, unless its default value tells
/// that it is not, as in `retries = 3`.
fn constructor_params(parameters: Node<'_>, source: &str) -> Vec<String> {
    let is_plain = |parameter: &Node<'_>| {
        parameter
            .child_by_field_name("right")
            .is_some_and(is_plain_literal)
    };
    let mut cursor = parameters.walk();
    let names = parameters
        .named_children(&mut cursor)
        .filter(|child| child.kind() != "comment" && !is_plain(child))
        .map(|child| node_text(child, source).to_string());
    names.collect()
}

fn collect_import_statement(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(source_node) = node.child_by_field_name("source") {
        push_import(ctx, source_node, source, pending);
    }
}

fn collect_export_source(node: Node<'_>, source: &str, ctx: &WalkCtx, pending: &mut PendingFacts) {
    if let Some(source_node) = node.child_by_field_name("source") {
        push_import(ctx, source_node, source, pending);
    }
}

fn collect_call_import(node: Node<'_>, source: &str, ctx: &WalkCtx, pending: &mut PendingFacts) {
    let Some(function) = node.child_by_field_name("function") else {
        return;
    };
    let is_require = function.kind() == "identifier" && node_text(function, source) == "require";
    let is_dynamic_import = function.kind() == "import";
    if !is_require && !is_dynamic_import {
        return;
    }
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return;
    };
    if let Some(first) = first_argument(arguments) {
        if first.kind() == "string" {
            push_import(ctx, first, source, pending);
        }
    }
}

/// A comment may stand before the argument, as in
/// `import(/* webpackChunkName: "about" */ './About')`.
fn first_argument(arguments: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = arguments.walk();
    let mut arguments = arguments.named_children(&mut cursor);
    arguments.find(|argument| argument.kind() != "comment")
}

fn push_import(ctx: &WalkCtx, source_node: Node<'_>, source: &str, pending: &mut PendingFacts) {
    pending.imports.push(PendingImport {
        site: Site::new(&ctx.file, source_node.byte_range()),
        from_package: ctx.package_id.clone(),
        line: line_of(source_node),
        specifier: unquote(node_text(source_node, source)),
    });
}

fn type_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|name| node_text(name, source).to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("anonymous_{}", line_of(node)))
}

fn qualify(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}
