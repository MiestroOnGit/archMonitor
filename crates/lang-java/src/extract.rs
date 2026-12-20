use crate::syntax::{
    annotation_names, declaration_name, has_modifier, is_function_boundary, is_inject_annotation,
    is_primitive_or_string, is_type_declaration, line_of, named_children, package_name,
    parent_package_name, qualify, type_node_name,
};
use archmonitor_plugin_api::{
    slash_path, ExtractContext, InjectionFact, InjectionSite, LanguageFacts, LanguageId,
    PackageFact, PackageId, SourceFile, TypeFact, TypeId, TypeKind, UnresolvedDependency,
};
use extract_common::node_text;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Tree};

struct TypeFrame {
    id: TypeId,
    qualified_name: String,
    kind: TypeKind,
}

struct CollectCtx<'a> {
    package: String,
    package_id: PackageId,
    file: PathBuf,
    source: &'a str,
    types: Vec<TypeFrame>,
    in_function: bool,
}

pub fn collect_file(
    _cx: &ExtractContext,
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let package = package_name(root, source);
    let relative = file.relative_path.clone();
    ensure_package_chain(facts, &package, &relative);

    let package_id = PackageId::new(&LanguageId::java(), &package);
    collect_imports(root, source, &package_id, &relative, facts);

    let mut ctx = CollectCtx {
        package,
        package_id,
        file: relative,
        source,
        types: Vec::new(),
        in_function: false,
    };
    visit_node(root, &mut ctx, facts);
}

fn ensure_package_chain(facts: &mut LanguageFacts, package: &str, file: &Path) {
    let mut current = package.to_string();
    loop {
        ensure_package(facts, &current, file, current == package);
        match parent_package_name(&current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
}

fn ensure_package(facts: &mut LanguageFacts, package: &str, file: &Path, owns_file: bool) {
    let id = PackageId::new(&LanguageId::java(), package);
    if let Some(existing) = facts.packages.iter_mut().find(|item| item.id == id) {
        if owns_file && !existing.files.iter().any(|path| path == file) {
            existing.files.push(file.to_path_buf());
        }
        if existing.path.as_os_str().is_empty() {
            existing.path = package_path_for_file(package, file);
        }
        return;
    }

    facts.packages.push(PackageFact {
        id: id.clone(),
        name: package.to_string(),
        language: LanguageId::java(),
        path: package_path_for_file(package, file),
        parent: parent_package_name(package)
            .map(|parent| PackageId::new(&LanguageId::java(), &parent)),
        files: if owns_file {
            vec![file.to_path_buf()]
        } else {
            Vec::new()
        },
    });
}

fn package_path_for_file(package: &str, file: &Path) -> PathBuf {
    let parent = file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    if package.is_empty() {
        return parent;
    }
    let suffix = package.replace('.', "/");
    let parent_slash = slash_path(&parent);
    if parent_slash.ends_with(&suffix) {
        parent
    } else {
        PathBuf::from(suffix)
    }
}

fn collect_imports(
    root: Node<'_>,
    source: &str,
    package_id: &PackageId,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    for child in named_children(root) {
        if child.kind() != "import_declaration" {
            continue;
        }
        if let Some(target) = import_target(child, source) {
            facts.unresolved.push(UnresolvedDependency {
                from_package: Some(package_id.clone()),
                from_file: file.to_path_buf(),
                line: line_of(child),
                target,
                external: false,
            });
        }
    }
}

fn import_target(node: Node<'_>, source: &str) -> Option<String> {
    let mut parts = Vec::new();
    let mut wildcard = false;
    for child in named_children(node) {
        match child.kind() {
            "identifier" | "scoped_identifier" => {
                parts.push(crate::syntax::dotted_name(child, source))
            }
            "asterisk" => wildcard = true,
            _ => {}
        }
    }
    let mut target = parts.join(".");
    if target.is_empty() {
        return None;
    }
    if wildcard {
        target.push_str(".*");
    }
    Some(target)
}

fn visit_node(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    if node.is_error() {
        for child in named_children(node) {
            visit_node(child, ctx, facts);
        }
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
    for child in named_children(node) {
        visit_node(child, ctx, facts);
    }
    ctx.in_function = previous;
}

fn visit_type_declaration(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let Some(name) = declaration_name(node, ctx.source) else {
        for child in named_children(node) {
            visit_node(child, ctx, facts);
        }
        return;
    };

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
    let nested_in_function = ctx.in_function;
    let is_static_nested = is_nested
        && !ctx.in_function
        && (has_modifier(node, ctx.source, "static")
            || matches!(kind, TypeKind::Interface | TypeKind::Enum)
            || node.kind() == "record_declaration"
            || node.kind() == "annotation_type_declaration"
            || parent.is_some_and(|frame| frame.kind == TypeKind::Interface));

    facts.types.push(TypeFact {
        id: id.clone(),
        name: name.to_string(),
        qualified_name: qualified_name.clone(),
        package_id: ctx.package_id.clone(),
        file: ctx.file.clone(),
        line,
        kind,
        parent_type: parent.map(|frame| frame.id.clone()),
        is_contract,
        is_concrete,
        is_nested,
        nested_in_function,
        is_static_nested,
    });

    collect_injections(node, &id, ctx, facts);

    ctx.types.push(TypeFrame {
        id,
        qualified_name,
        kind,
    });
    let previous_function = ctx.in_function;
    // Nested members of this type are not local unless they appear in a method.
    ctx.in_function = false;
    if let Some(body) = node.child_by_field_name("body") {
        for child in named_children(body) {
            visit_node(child, ctx, facts);
        }
    }
    ctx.in_function = previous_function;
    ctx.types.pop();
}

fn visit_anonymous_class(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    let class_body = named_children(node)
        .into_iter()
        .find(|child| child.kind() == "class_body");
    if let Some(body) = class_body {
        emit_anonymous(node, body, ctx, facts);
    } else {
        for child in named_children(node) {
            visit_node(child, ctx, facts);
        }
    }
}

fn visit_enum_constant(node: Node<'_>, ctx: &mut CollectCtx<'_>, facts: &mut LanguageFacts) {
    if let Some(body) = node.child_by_field_name("body") {
        emit_anonymous(node, body, ctx, facts);
    } else {
        for child in named_children(node) {
            visit_node(child, ctx, facts);
        }
    }
}

fn emit_anonymous(
    node: Node<'_>,
    body: Node<'_>,
    ctx: &mut CollectCtx<'_>,
    facts: &mut LanguageFacts,
) {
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
    facts.types.push(TypeFact {
        id: id.clone(),
        name: name.clone(),
        qualified_name: qualified_name.clone(),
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
    });
    collect_injections_from_body(body, &id, ctx, facts);

    ctx.types.push(TypeFrame {
        id,
        qualified_name,
        kind: TypeKind::Class,
    });
    let previous_function = ctx.in_function;
    ctx.in_function = false;
    for child in named_children(body) {
        visit_node(child, ctx, facts);
    }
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

fn classify_type(node: Node<'_>, source: &str) -> (TypeKind, bool, bool) {
    match node.kind() {
        "interface_declaration" | "annotation_type_declaration" => {
            (TypeKind::Interface, true, false)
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

fn collect_injections(
    node: Node<'_>,
    type_id: &TypeId,
    ctx: &CollectCtx<'_>,
    facts: &mut LanguageFacts,
) {
    if node.kind() == "record_declaration" {
        if let Some(parameters) = node.child_by_field_name("parameters") {
            emit_constructor_injection(parameters, type_id, ctx, facts, line_of(node));
        }
    }
    if let Some(body) = node.child_by_field_name("body") {
        collect_injections_from_body(body, type_id, ctx, facts);
    }
}

fn collect_injections_from_body(
    body: Node<'_>,
    type_id: &TypeId,
    ctx: &CollectCtx<'_>,
    facts: &mut LanguageFacts,
) {
    for child in named_children(body) {
        match child.kind() {
            "constructor_declaration" => {
                if let Some(parameters) = child.child_by_field_name("parameters") {
                    emit_constructor_injection(parameters, type_id, ctx, facts, line_of(child));
                }
            }
            "field_declaration" => emit_field_injections(child, type_id, ctx, facts),
            "enum_body_declarations" => {
                collect_injections_from_body(child, type_id, ctx, facts);
            }
            _ => {}
        }
    }
}

fn emit_constructor_injection(
    parameters: Node<'_>,
    type_id: &TypeId,
    ctx: &CollectCtx<'_>,
    facts: &mut LanguageFacts,
    line: u32,
) {
    let mut collaborators = Vec::new();
    for child in named_children(parameters) {
        if child.kind() != "formal_parameter" && child.kind() != "spread_parameter" {
            continue;
        }
        let type_name = parameter_type_name(child, ctx.source).unwrap_or_default();
        if type_name.is_empty() || is_primitive_or_string(&type_name) {
            continue;
        }
        collaborators.push(type_name);
    }
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Constructor,
        collaborator_count: collaborators.len() as u32,
        collaborators,
        file: ctx.file.clone(),
        line,
    });
}

fn emit_field_injections(
    field: Node<'_>,
    type_id: &TypeId,
    ctx: &CollectCtx<'_>,
    facts: &mut LanguageFacts,
) {
    let injected = annotation_names(field, ctx.source)
        .iter()
        .any(|name| is_inject_annotation(name));
    if !injected {
        return;
    }
    let type_name = field
        .child_by_field_name("type")
        .and_then(|ty| type_node_name(ty, ctx.source))
        .unwrap_or_default();
    if type_name.is_empty() {
        return;
    }
    let declarators = named_children(field)
        .into_iter()
        .filter(|child| child.kind() == "variable_declarator")
        .count()
        .max(1);
    for _ in 0..declarators {
        facts.injections.push(InjectionFact {
            type_id: type_id.clone(),
            site: InjectionSite::Field,
            collaborator_count: 1,
            collaborators: vec![type_name.clone()],
            file: ctx.file.clone(),
            line: line_of(field),
        });
    }
}

fn parameter_type_name(parameter: Node<'_>, source: &str) -> Option<String> {
    if let Some(ty) = parameter.child_by_field_name("type") {
        return type_node_name(ty, source);
    }
    named_children(parameter)
        .into_iter()
        .find(|child| {
            matches!(
                child.kind(),
                "type_identifier"
                    | "scoped_type_identifier"
                    | "generic_type"
                    | "integral_type"
                    | "floating_point_type"
                    | "boolean_type"
                    | "array_type"
                    | "annotated_type"
            )
        })
        .and_then(|ty| type_node_name(ty, source))
        .or_else(|| {
            let text = node_text(parameter, source);
            let stripped = crate::syntax::strip_type_syntax(text);
            if stripped.is_empty() {
                None
            } else {
                Some(stripped)
            }
        })
}

pub fn finalize_packages(facts: &mut LanguageFacts) {
    let mut by_id: BTreeMap<String, PackageFact> = BTreeMap::new();
    for package in facts.packages.drain(..) {
        by_id
            .entry(package.id.as_str().to_string())
            .and_modify(|existing| {
                for file in &package.files {
                    if !existing.files.iter().any(|path| path == file) {
                        existing.files.push(file.clone());
                    }
                }
            })
            .or_insert(package);
    }
    facts.packages = by_id.into_values().collect();
    for package in &mut facts.packages {
        package.files.sort();
        package.files.dedup();
    }
}
