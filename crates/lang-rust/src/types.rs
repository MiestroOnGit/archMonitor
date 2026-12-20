use crate::index::ModuleIndex;
use crate::paths::line_of;
use crate::scope::Scope;
use archmonitor_plugin_api::{slash_path, LanguageId, TypeFact, TypeId, TypeKind};
use extract_common::{node_text, Node};
use std::path::Path;

pub(crate) fn record_type(
    node: Node<'_>,
    source: &str,
    file: &Path,
    scope: &Scope,
    nested_scope: bool,
) -> Option<TypeFact> {
    let name_node = node.child_by_field_name("name")?;
    let name = node_text(name_node, source).to_string();
    if name.is_empty() {
        return None;
    }
    Some(type_fact(node, file, scope, nested_scope, name))
}

fn type_fact(
    node: Node<'_>,
    file: &Path,
    scope: &Scope,
    nested_scope: bool,
    name: String,
) -> TypeFact {
    let nested = nested_scope || scope.nested;
    let qualified_name = qualified_type_name(scope, nested, &name);
    let (kind, is_contract, is_concrete) = type_kind(node.kind());
    let line = line_of(node);
    TypeFact {
        id: TypeId::new(
            &LanguageId::rust(),
            &slash_path(file),
            &qualified_name,
            line,
        ),
        name,
        qualified_name,
        package_id: ModuleIndex::package_id(&scope.module),
        file: file.to_path_buf(),
        line,
        kind,
        parent_type: nested_parent(scope, nested),
        is_contract,
        is_concrete,
        is_nested: nested,
        nested_in_function: nested && scope.in_function,
        is_static_nested: false,
    }
}

fn qualified_type_name(scope: &Scope, nested: bool, name: &str) -> String {
    if !nested {
        return format!("{}::{name}", scope.module);
    }
    match &scope.parent_qualified {
        Some(parent) => format!("{parent}::{name}"),
        None => format!("{}::{name}", scope.module),
    }
}

fn nested_parent(scope: &Scope, nested: bool) -> Option<TypeId> {
    if nested {
        scope.parent_type.clone()
    } else {
        None
    }
}

fn type_kind(kind: &str) -> (TypeKind, bool, bool) {
    match kind {
        "trait_item" => (TypeKind::Trait, true, false),
        "enum_item" => (TypeKind::Enum, false, true),
        "union_item" => (TypeKind::Union, false, true),
        _ => (TypeKind::Struct, false, true),
    }
}
