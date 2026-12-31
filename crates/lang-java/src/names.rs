use crate::index::package_of_type;
use crate::syntax::qualify;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::TypeFact;

/// The type that `raw` names. Two source trees may declare the same type, and
/// the source does not show which one a build uses, so the result holds every
/// copy of it.
pub(crate) fn resolve_type_name(
    raw: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<Vec<TypeFact>> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }

    if let Some(found) = declared(name, walker) {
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
) -> Option<Vec<TypeFact>> {
    if let Some(found) = resolve_enclosing_nested(name, current, walker) {
        return Some(found);
    }
    if let Some(import) = explicit_import(name, walker) {
        return declared(import, walker);
    }
    if let Some(found) = unique_same_file(name, walker) {
        return Some(vec![found]);
    }
    if let Some(found) = same_package(name, walker) {
        return Some(found);
    }
    resolve_from_wildcards(name, walker)
}

fn declared(name: &str, walker: &ImplWalker<'_>) -> Option<Vec<TypeFact>> {
    meant(walker.types.copies(name), walker)
}

/// Which copies of a type the code means. A copy in its own file or directory
/// lies in its own source tree, so a build takes that one. Of the copies in
/// other trees the source does not show which one a build uses, so each counts.
fn meant(copies: &[&TypeFact], walker: &ImplWalker<'_>) -> Option<Vec<TypeFact>> {
    let in_file = |ty: &&&TypeFact| ty.file == walker.file;
    let in_directory = |ty: &&&TypeFact| ty.file.parent() == walker.file.parent();
    let nearest: Vec<&TypeFact> = match copies.iter().filter(in_file).count() {
        0 if copies.iter().any(|ty| in_directory(&ty)) => {
            copies.iter().filter(in_directory).copied().collect()
        }
        0 => copies.to_vec(),
        1 => copies.iter().filter(in_file).copied().collect(),
        // Local classes of two methods share their name, and nothing tells
        // them apart.
        _ => Vec::new(),
    };
    let nearest: Vec<TypeFact> = nearest.into_iter().cloned().collect();
    (!nearest.is_empty()).then_some(nearest)
}

/// The qualified names that `raw` can stand for, in the order Java tries them:
/// enclosing types, explicit imports, the package, then wildcard imports.
pub(crate) fn names_in_scope(
    raw: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> (Vec<String>, Vec<String>) {
    let name = raw.trim();
    let (head, tail) = name.split_at(name.find('.').unwrap_or(name.len()));
    let enclosing = walker.stack.iter().rev().chain([current]);
    let mut names: Vec<String> = enclosing
        .map(|ty| format!("{}.{name}", ty.qualified_name))
        .collect();
    if let Some(import) = explicit_import(head, walker) {
        names.push(format!("{import}{tail}"));
        return (names, Vec::new());
    }
    names.push(qualify(walker.package, name));
    let imports = walker.imports.iter().filter(|it| it.ends_with(".*"));
    let mut stars: Vec<_> = imports
        .map(|import| wildcard_candidate(import, name))
        .collect();
    stars.retain(|candidate| !names.contains(candidate));
    names.extend(stars.iter().cloned());
    names.push(name.to_string());
    (names, stars)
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
) -> Option<Vec<TypeFact>> {
    for ancestor in walker.stack.iter().rev() {
        let nested = format!("{}.{}", ancestor.qualified_name, name);
        if let Some(found) = declared(&nested, walker) {
            return Some(found);
        }
    }
    let nested_here = format!("{}.{}", current.qualified_name, name);
    declared(&nested_here, walker)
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

/// The top-level types of the package with this name. One package and one
/// name make one type, so several of them are its copies.
fn same_package(name: &str, walker: &ImplWalker<'_>) -> Option<Vec<TypeFact>> {
    let package = walker.package;
    let same_package: Vec<_> = walker
        .types
        .named(name)
        .iter()
        .filter(|ty| ty.parent_type.is_none() && package_of_type(ty) == package)
        .copied()
        .collect();
    meant(&same_package, walker)
}

fn resolve_from_wildcards(name: &str, walker: &ImplWalker<'_>) -> Option<Vec<TypeFact>> {
    let mut wildcards = walker.imports.iter().filter(|it| it.ends_with(".*"));
    wildcards.find_map(|import| {
        let candidate = wildcard_candidate(import, name);
        declared(&candidate, walker)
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
) -> Option<Vec<TypeFact>> {
    let (head, tail) = name.split_once('.')?;
    let outer = resolve_type_name(head, current, walker)?;
    // Copies share their name.
    let nested = format!("{}.{}", outer.first()?.qualified_name, tail);
    declared(&nested, walker)
}
