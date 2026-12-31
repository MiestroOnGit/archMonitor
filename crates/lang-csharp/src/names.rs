use crate::arity::WantedType;
use crate::imports::UsingDirective;
use crate::index::package_of_type;
use crate::syntax::{enclosing_namespaces, qualify};
use crate::walker::ImplWalker;
use archmonitor_plugin_api::TypeFact;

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
    resolve_from_namespaces(wanted, walker)
}

/// C# looks in the namespace of the code and then in each one around it. In
/// each it tries the types first, and then the usings that the namespace holds.
fn resolve_from_namespaces(wanted: WantedType<'_>, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    enclosing_namespaces(&walker.package).find_map(|namespace| {
        unique_in_namespace(wanted, namespace, walker)
            .or_else(|| resolve_from_usings(wanted, namespace, walker))
    })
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

fn unique_in_namespace(
    wanted: WantedType<'_>,
    namespace: &str,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let declared: Vec<_> = walker
        .types
        .named(wanted.name)
        .iter()
        .filter(|ty| ty.parent_type.is_none() && package_of_type(ty) == namespace)
        .filter(|ty| wanted.matches(ty))
        .collect();
    if declared.len() == 1 {
        Some((*declared[0]).clone())
    } else {
        None
    }
}

fn resolve_from_usings(
    wanted: WantedType<'_>,
    namespace: &str,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let held = walker.usings.iter();
    held.filter(|item| item.namespace == namespace)
        .find_map(|item| resolve_using_candidate(item, wanted, walker))
}

fn resolve_using_candidate(
    item: &UsingDirective,
    wanted: WantedType<'_>,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let types = walker.types;
    if item.alias.as_deref() == Some(wanted.name) {
        // `using Ids = Shop.Repo<int>;` names one arity, but the alias has none.
        return item
            .linked_type(&item.target, walker.index, walker.sites)
            .or_else(|| types.first_qualified(&item.target))
            .cloned();
    }
    if item.target.rsplit('.').next() == Some(wanted.name) {
        return wanted.qualified(&item.target, types);
    }
    wanted.qualified(&format!("{}.{}", item.target, wanted.name), types)
}

/// `Outer.Inner.Deep`, where only `Outer` is known by its short name, or
/// `Api.IPort`, where `Api` is a namespace beside the one of the code.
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
    if let Some(outer) = resolve_type_name(head, current, walker) {
        let nested = format!("{}.{}", outer.qualified_name, tail);
        return wanted.qualified(&nested, walker.types);
    }
    enclosing_namespaces(&walker.package)
        .find_map(|namespace| wanted.qualified(&qualify(namespace, wanted.name), walker.types))
}

/// A same-file name outside this namespace and the first matching using are
/// guesses. Only compare against types visible in the first applicable scope.
pub(crate) fn alternatives(
    wanted: WantedType<'_>,
    current: &TypeFact,
    source: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Vec<TypeFact> {
    if wanted.name.contains('.')
        || source.name != wanted.name
        || resolve_enclosing_nested(wanted, current, walker).is_some()
    {
        return Vec::new();
    }
    for namespace in enclosing_namespaces(&walker.package) {
        if let Some(local) = unique_in_namespace(wanted, namespace, walker) {
            return vec![local];
        }
        let imports = walker
            .usings
            .iter()
            .filter(|item| item.namespace == namespace);
        let mut candidates = Vec::new();
        for item in imports {
            if item.alias.as_deref() == Some(wanted.name) {
                return Vec::new();
            }
            if let Some(ty) = resolve_using_candidate(item, wanted, walker) {
                candidates.push(ty);
            }
        }
        if !candidates.is_empty() {
            return candidates;
        }
    }
    Vec::new()
}
