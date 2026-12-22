use crate::arity::WantedType;
use crate::imports::UsingDirective;
use crate::index::package_of_type;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::TypeFact;
use extract_common::TypeLookup;

pub(crate) fn resolve_type_name(
    wanted: WantedType<'_>,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let name = wanted.name.trim();
    if name.is_empty() {
        return None;
    }

    if let Some(found) = wanted.qualified(name, walker.types) {
        return Some(found);
    }

    if name.contains('.') {
        return resolve_nested_or_qualified(wanted, current, walker);
    }

    resolve_simple_type_name(wanted, current, walker)
}

fn resolve_simple_type_name(
    wanted: WantedType<'_>,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    if let Some(found) = resolve_enclosing_nested(wanted, current, walker) {
        return Some(found);
    }
    if let Some(found) = unique_same_file(wanted, walker) {
        return Some(found);
    }
    if let Some(found) = unique_same_package(wanted, walker) {
        return Some(found);
    }
    resolve_from_usings(wanted, walker)
}

fn resolve_enclosing_nested(
    wanted: WantedType<'_>,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    for ancestor in walker.stack.iter().rev() {
        let nested = format!("{}.{}", ancestor.qualified_name, wanted.name);
        if let Some(found) = wanted.qualified(&nested, walker.types) {
            return Some(found);
        }
    }
    let nested_here = format!("{}.{}", current.qualified_name, wanted.name);
    wanted.qualified(&nested_here, walker.types)
}

fn unique_same_file(wanted: WantedType<'_>, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let same_file: Vec<_> = walker
        .originals
        .named(wanted.name)
        .iter()
        .filter(|ty| ty.file == walker.file && wanted.matches(ty))
        .collect();
    if same_file.len() == 1 {
        wanted.qualified(&same_file[0].qualified_name, walker.types)
    } else {
        None
    }
}

fn unique_same_package(wanted: WantedType<'_>, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let package = walker.package.as_str();
    let same_package: Vec<_> = walker
        .types
        .named(wanted.name)
        .iter()
        .filter(|ty| ty.parent_type.is_none() && package_of_type(ty) == package)
        .filter(|ty| wanted.matches(ty))
        .collect();
    if same_package.len() == 1 {
        Some((*same_package[0]).clone())
    } else {
        None
    }
}

fn resolve_from_usings(wanted: WantedType<'_>, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    for item in walker.usings {
        if let Some(found) = resolve_using_candidate(item, wanted, walker.types) {
            return Some(found);
        }
    }
    None
}

fn resolve_using_candidate(
    item: &UsingDirective,
    wanted: WantedType<'_>,
    types: &TypeLookup<'_>,
) -> Option<TypeFact> {
    if item.alias.as_deref() == Some(wanted.name) {
        // `using Ids = Shop.Repo<int>;` names one arity, but the alias has none.
        return types.first_qualified(&item.target).cloned();
    }
    if item.target.rsplit('.').next() == Some(wanted.name) {
        return wanted.qualified(&item.target, types);
    }
    wanted.qualified(&format!("{}.{}", item.target, wanted.name), types)
}

/// `Outer.Inner.Deep`, where only `Outer` is known by its short name.
fn resolve_nested_or_qualified(
    wanted: WantedType<'_>,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let (head, tail) = wanted.name.split_once('.')?;
    let head = WantedType {
        name: head,
        arity: None,
    };
    let outer = resolve_type_name(head, current, walker)?;
    let nested = format!("{}.{}", outer.qualified_name, tail);
    wanted.qualified(&nested, walker.types)
}
