use crate::index::ModuleIndex;
use crate::paths::{join_module_path, UseItem};
use crate::pending::{PendingImpl, PendingInjection};
use crate::uses::{absolutize, longest_module_prefix};
use archmonitor_plugin_api::{TypeFact, TypeId};
use std::path::Path;

pub(crate) fn lookup_type<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    pending: &PendingImpl,
    path: &[String],
    indexed: impl FnOnce() -> Option<&'a TypeFact>,
) -> Option<&'a TypeFact> {
    lookup_type_fact(
        index,
        types,
        &pending.from_module,
        path,
        &pending.aliases,
        indexed,
    )
}

pub(crate) fn lookup_named_type<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    pending: &PendingInjection,
    indexed: impl FnOnce() -> Option<&'a TypeFact>,
) -> Option<TypeId> {
    if pending.type_path.len() == 1 {
        if let Some(found) = local_named_type(
            types,
            &pending.from_module,
            &pending.file,
            &pending.type_name,
        ) {
            return Some(found.id.clone());
        }
    }
    lookup_type_fact(
        index,
        types,
        &pending.from_module,
        &pending.type_path,
        &pending.aliases,
        indexed,
    )
    .map(|ty| ty.id.clone())
}

fn local_named_type<'a>(
    types: &'a [TypeFact],
    from_module: &str,
    file: &Path,
    type_name: &str,
) -> Option<&'a TypeFact> {
    types.iter().find(|ty| {
        ty.file == file
            && ty.name == type_name
            && ty.package_id == ModuleIndex::package_id(from_module)
    })
}

pub(crate) fn lookup_type_fact<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    from_module: &str,
    path: &[String],
    aliases: &[UseItem],
    indexed: impl FnOnce() -> Option<&'a TypeFact>,
) -> Option<&'a TypeFact> {
    if path.is_empty() {
        return None;
    }
    let item = UseItem {
        segments: expand_alias(path, aliases),
        alias: None,
        wildcard: false,
    };
    let absolute = absolutize(index, from_module, &item.segments)?;
    find_type_for_path(index, types, from_module, &absolute, indexed)
}

fn find_type_for_path<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    from_module: &str,
    absolute: &[String],
    indexed: impl FnOnce() -> Option<&'a TypeFact>,
) -> Option<&'a TypeFact> {
    let type_name = absolute.last()?;
    let qualified = type_in_module_prefix(index, types, absolute, type_name);
    let local = type_in_module(types, from_module, type_name);
    if absolute.len() == 1 && local.is_some() {
        return local;
    }
    let module = join_module_path(&absolute[..absolute.len() - 1]);
    if qualified.is_some() && index.modules.contains_key(&module) {
        return qualified;
    }
    // A sole suffix, including one in our module for a qualified path, can
    // name a different type from an alias or re-export in this build.
    indexed().or(qualified).or(local).or_else(|| {
        types
            .iter()
            .find(|ty| ty.name == *type_name && !ty.is_nested)
    })
}

fn type_in_module_prefix<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    absolute: &[String],
    type_name: &str,
) -> Option<&'a TypeFact> {
    if absolute.len() <= 1 {
        return None;
    }
    let module = longest_module_prefix(index, &absolute[..absolute.len() - 1])?;
    type_in_module(types, &module, type_name)
}

fn type_in_module<'a>(
    types: &'a [TypeFact],
    module: &str,
    type_name: &str,
) -> Option<&'a TypeFact> {
    types.iter().find(|ty| {
        ty.name == type_name && ty.package_id == ModuleIndex::package_id(module) && !ty.is_nested
    })
}

fn expand_alias(path: &[String], aliases: &[UseItem]) -> Vec<String> {
    if path.len() != 1 {
        return path.to_vec();
    }
    match matching_alias(path, aliases) {
        Some(alias) => alias.segments.clone(),
        None => path.to_vec(),
    }
}

fn matching_alias<'a>(path: &[String], aliases: &'a [UseItem]) -> Option<&'a UseItem> {
    aliases.iter().find(|item| alias_matches(item, &path[0]))
}

fn alias_matches(item: &UseItem, name: &str) -> bool {
    item.alias.as_deref() == Some(name)
        || (item.alias.is_none() && item.segments.last().map(String::as_str) == Some(name))
}
