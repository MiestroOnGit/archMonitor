//! Tree-sitter extraction of TypeScript packages, types, imports, and injection.

use crate::paths::{package_name, parent_dir, unquote};
use archmonitor_plugin_api::{
    slash_path, InjectionFact, InjectionSite, LanguageId, PackageFact, PackageId, SourceFile,
    TypeFact, TypeId, TypeKind,
};
use extract_common::node_text;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Tree};

#[derive(Clone, Debug)]
pub struct PendingImport {
    pub from_file: PathBuf,
    pub from_package: PackageId,
    pub line: u32,
    pub specifier: String,
}

#[derive(Clone, Debug)]
pub struct PendingImpl {
    pub implementor: TypeId,
    pub implementor_concrete: bool,
    pub contract_name: String,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct ImportBinding {
    pub file: PathBuf,
    pub local_name: String,
    pub specifier: String,
    pub imported_name: String,
}

#[derive(Default)]
pub struct PendingFacts {
    pub packages: BTreeMap<String, PackageFact>,
    pub types: Vec<TypeFact>,
    pub injections: Vec<InjectionFact>,
    pub imports: Vec<PendingImport>,
    pub implementations: Vec<PendingImpl>,
    pub bindings: Vec<ImportBinding>,
}

#[derive(Clone)]
struct WalkCtx {
    package_id: PackageId,
    file: PathBuf,
    name_prefix: String,
    parent_type: Option<TypeId>,
    in_function: bool,
    in_namespace: bool,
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
        in_namespace: false,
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
        "class_declaration" | "abstract_class_declaration" | "class" => {
            emit_class(node, source, language, ctx, pending);
            return;
        }
        "interface_declaration" => {
            emit_interface(node, source, language, ctx, pending);
            return;
        }
        "enum_declaration" => {
            emit_enum(node, source, language, ctx, pending);
            return;
        }
        "internal_module" | "module" => {
            let mut next = ctx.clone();
            if let Some(name) = node.child_by_field_name("name") {
                let ns = node_text(name, source).trim_matches('"').trim_matches('\'');
                next.name_prefix = qualify(&ctx.name_prefix, ns);
            }
            next.in_namespace = true;
            visit_children(node, source, language, &next, pending);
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
        "import_require_clause" => {
            if let Some(source_node) = node.child_by_field_name("source") {
                push_import(ctx, source_node, source, pending);
            }
        }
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
    let abstract_class = node.kind() == "abstract_class_declaration";
    let name = type_name(node, source);
    let line = line_of(node);
    let qualified = qualify(&ctx.name_prefix, &name);
    let id = TypeId::new(language, &slash_path(&ctx.file), &qualified, line);
    let nested = ctx.parent_type.is_some() || ctx.in_function || ctx.in_namespace;
    pending.types.push(TypeFact {
        id: id.clone(),
        name: name.clone(),
        qualified_name: qualified.clone(),
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind: if abstract_class {
            TypeKind::AbstractClass
        } else {
            TypeKind::Class
        },
        parent_type: ctx.parent_type.clone(),
        is_contract: abstract_class,
        is_concrete: !abstract_class,
        is_nested: nested,
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
    collect_heritage(node, source, &id, !abstract_class, ctx, pending);
    let mut next = ctx.clone();
    next.parent_type = Some(id);
    next.name_prefix = qualified;
    next.in_function = false;
    visit_children(node, source, language, &next, pending);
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
    let nested = ctx.parent_type.is_some() || ctx.in_function || ctx.in_namespace;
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
        is_nested: nested,
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
    let mut next = ctx.clone();
    next.parent_type = Some(id);
    next.name_prefix = qualified;
    visit_children(node, source, language, &next, pending);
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
    let nested = ctx.parent_type.is_some() || ctx.in_function || ctx.in_namespace;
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
        is_nested: nested,
        nested_in_function: ctx.in_function,
        is_static_nested: false,
    });
}

fn collect_heritage(
    node: Node<'_>,
    source: &str,
    implementor: &TypeId,
    concrete: bool,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "class_heritage" {
            continue;
        }
        let mut heritage = child.walk();
        for clause in child.children(&mut heritage) {
            match clause.kind() {
                "implements_clause" => {
                    for name in heritage_names(clause, source) {
                        pending.implementations.push(PendingImpl {
                            implementor: implementor.clone(),
                            implementor_concrete: concrete,
                            contract_name: name,
                            file: ctx.file.clone(),
                            line: line_of(clause),
                        });
                    }
                }
                "extends_clause" => {
                    for name in heritage_names(clause, source) {
                        pending.implementations.push(PendingImpl {
                            implementor: implementor.clone(),
                            implementor_concrete: concrete,
                            contract_name: name,
                            file: ctx.file.clone(),
                            line: line_of(clause),
                        });
                    }
                }
                _ => {}
            }
        }
    }
}

fn heritage_names(node: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(name) = type_ref_name(child, source) {
            names.push(name);
        }
    }
    names
}

fn type_ref_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "type_identifier" | "identifier" | "nested_type_identifier" | "nested_identifier" => {
            Some(last_segment(node_text(node, source)))
        }
        "generic_type" => node
            .child_by_field_name("name")
            .and_then(|name| type_ref_name(name, source)),
        "member_expression" => node
            .child_by_field_name("property")
            .map(|property| node_text(property, source).to_string()),
        _ => {
            let text = node_text(node, source);
            if text.is_empty() {
                None
            } else {
                Some(last_segment(text.split('<').next().unwrap_or(text)))
            }
        }
    }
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

fn constructor_params(parameters: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = parameters.walk();
    for child in parameters.named_children(&mut cursor) {
        match child.kind() {
            "required_parameter" | "optional_parameter" => {
                if let Some(pattern) = child
                    .child_by_field_name("pattern")
                    .or_else(|| child.child_by_field_name("name"))
                {
                    if pattern.kind() == "this" {
                        continue;
                    }
                    names.push(node_text(pattern, source).to_string());
                }
            }
            "identifier" | "rest_pattern" | "assignment_pattern" | "object_pattern"
            | "array_pattern" => {
                names.push(node_text(child, source).to_string());
            }
            _ => {}
        }
    }
    names
}

fn collect_import_statement(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(source_node) = node.child_by_field_name("source") {
        let specifier = push_import(ctx, source_node, source, pending);
        collect_import_bindings(node, source, ctx, &specifier, pending);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "import_require_clause" {
            if let Some(source_node) = child.child_by_field_name("source") {
                let specifier = push_import(ctx, source_node, source, pending);
                if let Some(local) = child.named_child(0) {
                    pending.bindings.push(ImportBinding {
                        file: ctx.file.clone(),
                        local_name: node_text(local, source).to_string(),
                        specifier,
                        imported_name: "default".into(),
                    });
                }
            }
        }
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
    if let Some(first) = arguments.named_child(0) {
        if first.kind() == "string" {
            push_import(ctx, first, source, pending);
        }
    }
}

fn collect_import_bindings(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    specifier: &str,
    pending: &mut PendingFacts,
) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "import_clause" {
            continue;
        }
        let mut clause = child.walk();
        for item in child.named_children(&mut clause) {
            match item.kind() {
                "identifier" => pending.bindings.push(ImportBinding {
                    file: ctx.file.clone(),
                    local_name: node_text(item, source).to_string(),
                    specifier: specifier.to_string(),
                    imported_name: node_text(item, source).to_string(),
                }),
                "named_imports" => {
                    let mut imports = item.walk();
                    for specifier_node in item.named_children(&mut imports) {
                        if specifier_node.kind() != "import_specifier" {
                            continue;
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
                }
                _ => {}
            }
        }
    }
}

fn push_import(
    ctx: &WalkCtx,
    source_node: Node<'_>,
    source: &str,
    pending: &mut PendingFacts,
) -> String {
    let specifier = unquote(node_text(source_node, source));
    pending.imports.push(PendingImport {
        from_file: ctx.file.clone(),
        from_package: ctx.package_id.clone(),
        line: line_of(source_node),
        specifier: specifier.clone(),
    });
    specifier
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

fn last_segment(name: &str) -> String {
    name.rsplit(['.', ':'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_string()
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}
