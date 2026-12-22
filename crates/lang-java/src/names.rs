use crate::index::package_of_type;
use crate::syntax::qualify;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::TypeFact;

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
    if let Some(import) = explicit_import(name, walker) {
        return walker.types.unique_qualified(import);
    }
    if let Some(found) = unique_same_file(name, walker) {
        return Some(found);
    }
    if let Some(found) = unique_same_package(name, walker) {
        return Some(found);
    }
    resolve_from_wildcards(name, walker)
}

/// The qualified names that `raw` can stand for, in the order Java tries them:
/// enclosing types, explicit imports, the package, then wildcard imports.
pub(crate) fn names_in_scope(
    raw: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Vec<String> {
    let name = raw.trim();
    let (head, tail) = name.split_at(name.find('.').unwrap_or(name.len()));
    let enclosing = walker.stack.iter().rev().chain([current]);
    let mut names: Vec<String> = enclosing
        .map(|ty| format!("{}.{name}", ty.qualified_name))
        .collect();
    if let Some(import) = explicit_import(head, walker) {
        names.push(format!("{import}{tail}"));
        return names;
    }
    names.push(qualify(walker.package, name));
    let wildcards = walker.imports.iter().filter(|it| it.ends_with(".*"));
    names.extend(wildcards.map(|import| wildcard_candidate(import, name)));
    names.push(name.to_string());
    names
}

/// `import a.Port;` hides every other `Port` outside the enclosing types, also when
/// it names a library.
fn explicit_import<'a>(name: &str, walker: &ImplWalker<'a>) -> Option<&'a str> {
    let mut imports = walker.imports.iter().map(String::as_str);
    imports.find(|import| import.rsplit('.').next() == Some(name))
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

fn resolve_from_wildcards(name: &str, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let mut wildcards = walker.imports.iter().filter(|it| it.ends_with(".*"));
    wildcards.find_map(|import| {
        let candidate = wildcard_candidate(import, name);
        walker.types.unique_qualified(&candidate)
    })
}

fn wildcard_candidate(import: &str, name: &str) -> String {
    let pkg = import.trim_end_matches(".*");
    if pkg.is_empty() {
        name.to_string()
    } else {
        format!("{pkg}.{name}")
    }
}

/// `Outer.Inner.Deep`, where only `Outer` is known by its short name.
fn resolve_nested_or_qualified(
    name: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let (head, tail) = name.split_once('.')?;
    let outer = resolve_type_name(head, current, walker)?;
    let nested = format!("{}.{}", outer.qualified_name, tail);
    walker.types.unique_qualified(&nested)
}
