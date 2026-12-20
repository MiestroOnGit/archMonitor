use crate::modules::{normalize_rel, ModuleIndex};
use crate::paths::{
    children, collect_use_items, is_constructor_name, line_of, named_children, type_path_segments,
    UseItem,
};
use archmonitor_plugin_api::{slash_path, LanguageId, SourceFile, TypeFact, TypeId, TypeKind};
use extract_common::{node_text, Node, Tree};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PendingUse {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub item: UseItem,
}

#[derive(Clone, Debug)]
pub struct PendingImpl {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub trait_path: Vec<String>,
    pub type_path: Vec<String>,
    pub aliases: Vec<UseItem>,
}

#[derive(Clone, Debug)]
pub struct PendingExtern {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct PendingInjection {
    pub from_module: String,
    pub type_name: String,
    pub type_path: Vec<String>,
    pub aliases: Vec<UseItem>,
    pub collaborators: Vec<String>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Default)]
pub struct Collected {
    pub types: Vec<TypeFact>,
    pub uses: Vec<PendingUse>,
    pub impls: Vec<PendingImpl>,
    pub externs: Vec<PendingExtern>,
    pub injections: Vec<PendingInjection>,
}

#[derive(Clone, Debug)]
struct Scope {
    module: String,
    parent_type: Option<TypeId>,
    parent_qualified: Option<String>,
    nested: bool,
    in_function: bool,
}

pub fn collect_file(
    index: &ModuleIndex,
    file: &SourceFile,
    tree: &Tree,
    collected: &mut Collected,
) {
    let relative = normalize_rel(&file.relative_path);
    let Some(file_module) = index.file_module(&relative) else {
        return;
    };
    let mut aliases = Vec::new();
    let scope = Scope {
        module: file_module.module.clone(),
        parent_type: None,
        parent_qualified: None,
        nested: false,
        in_function: false,
    };
    walk_items(
        tree.root_node(),
        &file.contents,
        &relative,
        &scope,
        collected,
        &mut aliases,
        false,
    );
}

fn walk_items(
    node: Node<'_>,
    source: &str,
    file: &PathBuf,
    scope: &Scope,
    collected: &mut Collected,
    aliases: &mut Vec<UseItem>,
    nested_scope: bool,
) {
    for child in children(node) {
        match child.kind() {
            "use_declaration" => {
                let mut items = Vec::new();
                collect_use_items(child, source, &[], &mut items);
                for item in items {
                    aliases.push(item.clone());
                    collected.uses.push(PendingUse {
                        from_module: scope.module.clone(),
                        from_file: file.clone(),
                        line: line_of(child),
                        item,
                    });
                }
            }
            "extern_crate_declaration" => {
                if let Some(name) = child.child_by_field_name("name") {
                    collected.externs.push(PendingExtern {
                        from_module: scope.module.clone(),
                        from_file: file.clone(),
                        line: line_of(child),
                        name: node_text(name, source).to_string(),
                    });
                }
            }
            "mod_item" => {
                if let Some(body) = child.child_by_field_name("body") {
                    if let Some(name_node) = child.child_by_field_name("name") {
                        let name = node_text(name_node, source);
                        let mut inner = scope.clone();
                        inner.module = format!("{}::{name}", scope.module);
                        inner.nested = nested_scope;
                        let mut inner_aliases = Vec::new();
                        walk_items(
                            body,
                            source,
                            file,
                            &inner,
                            collected,
                            &mut inner_aliases,
                            nested_scope,
                        );
                    }
                }
            }
            "struct_item" | "enum_item" | "union_item" | "trait_item" => {
                if let Some(type_fact) = record_type(child, source, file, scope, nested_scope) {
                    let type_id = type_fact.id.clone();
                    let qualified = type_fact.qualified_name.clone();
                    collected.types.push(type_fact);
                    if child.kind() == "trait_item" {
                        if let Some(body) = child.child_by_field_name("body") {
                            let mut inner = scope.clone();
                            inner.parent_type = Some(type_id);
                            inner.parent_qualified = Some(qualified);
                            inner.nested = true;
                            walk_nested(body, source, file, &inner, collected, aliases);
                        }
                    }
                }
            }
            "impl_item" => {
                handle_impl(child, source, file, scope, collected, aliases, nested_scope);
            }
            "function_item" => {
                if let Some(body) = child.child_by_field_name("body") {
                    let mut inner = scope.clone();
                    inner.nested = true;
                    inner.in_function = true;
                    walk_nested(body, source, file, &inner, collected, aliases);
                }
            }
            "ERROR" => {
                walk_items(child, source, file, scope, collected, aliases, nested_scope);
            }
            _ => {
                if child.is_error() || (child.has_error() && !child.is_named()) {
                    walk_items(child, source, file, scope, collected, aliases, nested_scope);
                } else if nested_scope {
                    walk_nested(child, source, file, scope, collected, aliases);
                }
            }
        }
    }
}

fn walk_nested(
    node: Node<'_>,
    source: &str,
    file: &PathBuf,
    scope: &Scope,
    collected: &mut Collected,
    aliases: &mut Vec<UseItem>,
) {
    match node.kind() {
        "struct_item" | "enum_item" | "union_item" | "trait_item" => {
            if let Some(type_fact) = record_type(node, source, file, scope, true) {
                let type_id = type_fact.id.clone();
                let qualified = type_fact.qualified_name.clone();
                collected.types.push(type_fact);
                if let Some(body) = node.child_by_field_name("body") {
                    let mut inner = scope.clone();
                    inner.parent_type = Some(type_id);
                    inner.parent_qualified = Some(qualified);
                    inner.nested = true;
                    walk_nested(body, source, file, &inner, collected, aliases);
                }
            }
        }
        "impl_item" => {
            handle_impl(node, source, file, scope, collected, aliases, true);
        }
        "function_item" => {
            if let Some(body) = node.child_by_field_name("body") {
                let mut inner = scope.clone();
                inner.nested = true;
                inner.in_function = true;
                walk_nested(body, source, file, &inner, collected, aliases);
            }
        }
        "mod_item" => {
            // Nested modules stay packages. Types inside them are not nested types.
            if let Some(body) = node.child_by_field_name("body") {
                if let Some(name_node) = node.child_by_field_name("name") {
                    let name = node_text(name_node, source);
                    let mut inner = scope.clone();
                    inner.module = format!("{}::{name}", scope.module);
                    inner.parent_type = None;
                    inner.parent_qualified = None;
                    inner.nested = false;
                    inner.in_function = false;
                    let mut inner_aliases = Vec::new();
                    walk_items(
                        body,
                        source,
                        file,
                        &inner,
                        collected,
                        &mut inner_aliases,
                        false,
                    );
                }
            }
        }
        "use_declaration" => {
            let mut items = Vec::new();
            collect_use_items(node, source, &[], &mut items);
            for item in items {
                aliases.push(item.clone());
                collected.uses.push(PendingUse {
                    from_module: scope.module.clone(),
                    from_file: file.clone(),
                    line: line_of(node),
                    item,
                });
            }
        }
        _ => {
            for child in children(node) {
                walk_nested(child, source, file, scope, collected, aliases);
            }
        }
    }
}

fn handle_impl(
    node: Node<'_>,
    source: &str,
    file: &PathBuf,
    scope: &Scope,
    collected: &mut Collected,
    aliases: &mut Vec<UseItem>,
    nested_scope: bool,
) {
    let type_path = node
        .child_by_field_name("type")
        .map(|ty| type_path_segments(ty, source))
        .unwrap_or_default();
    if let Some(trait_node) = node.child_by_field_name("trait") {
        if !is_negative_impl(node) {
            collected.impls.push(PendingImpl {
                from_module: scope.module.clone(),
                from_file: file.clone(),
                line: line_of(node),
                trait_path: type_path_segments(trait_node, source),
                type_path: type_path.clone(),
                aliases: aliases.clone(),
            });
        }
    }

    let impl_type_name = type_path.last().cloned();
    if let Some(body) = node.child_by_field_name("body") {
        collect_impl_injections(
            body,
            source,
            file,
            scope,
            collected,
            impl_type_name.as_deref(),
            &type_path,
            aliases,
        );
        let mut inner = scope.clone();
        inner.nested = true;
        if nested_scope {
            inner.in_function = scope.in_function;
        }
        if let Some(name) = impl_type_name {
            inner.parent_qualified = Some(match &scope.parent_qualified {
                Some(parent) => format!("{parent}::{name}"),
                None => format!("{}::{name}", scope.module),
            });
        }
        walk_nested(body, source, file, &inner, collected, aliases);
    }
}

fn collect_impl_injections(
    body: Node<'_>,
    source: &str,
    file: &PathBuf,
    scope: &Scope,
    collected: &mut Collected,
    type_name: Option<&str>,
    type_path: &[String],
    aliases: &[UseItem],
) {
    let Some(type_name) = type_name else {
        return;
    };
    for child in children(body) {
        if child.kind() != "function_item" && child.kind() != "function_signature_item" {
            continue;
        }
        let Some(name_node) = child.child_by_field_name("name") else {
            continue;
        };
        let name = node_text(name_node, source);
        if !is_constructor_name(name) {
            continue;
        }
        let Some(parameters) = child.child_by_field_name("parameters") else {
            continue;
        };
        let collaborators = constructor_collaborators(parameters, source);
        collected.injections.push(PendingInjection {
            from_module: scope.module.clone(),
            type_name: type_name.to_string(),
            type_path: type_path.to_vec(),
            aliases: aliases.to_vec(),
            collaborators,
            file: file.clone(),
            line: line_of(child),
        });
    }
}

fn constructor_collaborators(parameters: Node<'_>, source: &str) -> Vec<String> {
    let mut collaborators = Vec::new();
    for child in named_children(parameters) {
        match child.kind() {
            "self_parameter" => {}
            "parameter" => {
                if let Some(pattern) = child.child_by_field_name("pattern") {
                    if pattern.kind() == "self" || node_text(pattern, source) == "self" {
                        continue;
                    }
                }
                let ty = child
                    .child_by_field_name("type")
                    .map(|ty| node_text(ty, source).trim().to_string())
                    .unwrap_or_else(|| "_".to_string());
                collaborators.push(ty);
            }
            _ => {}
        }
    }
    collaborators
}

fn record_type(
    node: Node<'_>,
    source: &str,
    file: &PathBuf,
    scope: &Scope,
    nested_scope: bool,
) -> Option<TypeFact> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, source).to_string();
    if name.is_empty() {
        return None;
    }
    let nested = nested_scope || scope.nested;
    let qualified_name = if nested {
        match &scope.parent_qualified {
            Some(parent) => format!("{parent}::{name}"),
            None => format!("{}::{name}", scope.module),
        }
    } else {
        format!("{}::{name}", scope.module)
    };
    let (kind, is_contract, is_concrete) = match node.kind() {
        "trait_item" => (TypeKind::Trait, true, false),
        "enum_item" => (TypeKind::Enum, false, true),
        "union_item" => (TypeKind::Union, false, true),
        _ => (TypeKind::Struct, false, true),
    };
    let line = line_of(node);
    Some(TypeFact {
        id: TypeId::new(
            &LanguageId::rust(),
            &slash_path(file),
            &qualified_name,
            line,
        ),
        name,
        qualified_name,
        package_id: ModuleIndex::package_id(&scope.module),
        file: file.clone(),
        line,
        kind,
        parent_type: if nested {
            scope.parent_type.clone()
        } else {
            None
        },
        is_contract,
        is_concrete,
        is_nested: nested,
        nested_in_function: nested && scope.in_function,
        is_static_nested: false,
    })
}

fn is_negative_impl(node: Node<'_>) -> bool {
    children(node).iter().any(|child| child.kind() == "!")
}

