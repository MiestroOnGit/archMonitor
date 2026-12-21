use crate::index::package_of_type;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::TypeFact;
use extract_common::TypeLookup;

pub(crate) fn resolve_type_name(
    raw: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }

    if let Some(found) = walker.types.unique_qualified(name) {
        return Some(found);
    }

    if name.contains('.') {
        return resolve_nested_or_qualified(name, current, walker);
    }

    resolve_simple_type_name(name, current, walker)
}

fn resolve_simple_type_name(
    name: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    if let Some(found) = resolve_enclosing_nested(name, current, walker) {
        return Some(found);
    }
    if let Some(found) = unique_same_file(name, walker) {
        return Some(found);
    }
    if let Some(found) = unique_same_package(name, walker) {
        return Some(found);
    }
    resolve_from_imports(name, walker)
}

fn resolve_enclosing_nested(
    name: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    for ancestor in walker.stack.iter().rev() {
        let nested = format!("{}.{}", ancestor.qualified_name, name);
        if let Some(found) = walker.types.unique_qualified(&nested) {
            return Some(found);
        }
    }
    let nested_here = format!("{}.{}", current.qualified_name, name);
    walker.types.unique_qualified(&nested_here)
}

fn unique_same_file(name: &str, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let same_file: Vec<_> = walker
        .types
        .named(name)
        .iter()
        .filter(|ty| ty.file == walker.file)
        .collect();
    if same_file.len() == 1 {
        Some((*same_file[0]).clone())
    } else {
        None
    }
}

fn unique_same_package(name: &str, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let package = walker.package;
    let same_package: Vec<_> = walker
        .types
        .named(name)
        .iter()
        .filter(|ty| ty.parent_type.is_none() && package_of_type(ty) == package)
        .collect();
    if same_package.len() == 1 {
        Some((*same_package[0]).clone())
    } else {
        None
    }
}

fn resolve_from_imports(name: &str, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    for import in walker.imports {
        if let Some(found) = resolve_import_candidate(import, name, walker.types) {
            return Some(found);
        }
    }
    None
}

fn resolve_import_candidate(import: &str, name: &str, types: &TypeLookup<'_>) -> Option<TypeFact> {
    if import.ends_with(".*") {
        return types.unique_qualified(&wildcard_candidate(import, name));
    }
    if import.rsplit('.').next() == Some(name) {
        return types.unique_qualified(import);
    }
    None
}

fn wildcard_candidate(import: &str, name: &str) -> String {
    let pkg = import.trim_end_matches(".*");
    if pkg.is_empty() {
        name.to_string()
    } else {
        format!("{pkg}.{name}")
    }
}

fn resolve_nested_or_qualified(
    name: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let (head, tail) = name.split_once('.')?;
    let outer = resolve_type_name(head, current, walker)?;
    let nested = format!("{}.{}", outer.qualified_name, tail);
    if let Some(found) = walker.types.unique_qualified(&nested) {
        return Some(found);
    }
    // Tail may itself be nested: Outer.Inner.Deep
    if tail.contains('.') {
        return resolve_nested_or_qualified(&nested, current, walker);
    }
    None
}
