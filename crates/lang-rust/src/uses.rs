pub(crate) mod inline;

use crate::index::ModuleIndex;
use crate::paths::{join_module_path, split_module_path, UseItem};
use crate::pending::{Collected, PendingUse};
use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub(crate) enum ResolvedTarget {
    Package {
        module: String,
        file: Option<PathBuf>,
    },
    External,
    Missing,
}

enum UsePrefix {
    Index(usize),
    Raw,
    Missing,
}

pub(crate) fn resolve_use(index: &ModuleIndex, pending: &PendingUse) -> ResolvedTarget {
    resolve_segments(index, &pending.from_module, &pending.item)
}

pub(crate) fn resolve_segments(
    index: &ModuleIndex,
    from_module: &str,
    item: &UseItem,
) -> ResolvedTarget {
    let Some(absolute) = absolutize(index, from_module, &item.segments) else {
        return ResolvedTarget::Missing;
    };
    if absolute.is_empty() {
        return ResolvedTarget::Missing;
    }
    package_or_external(index, &absolute)
}

fn package_or_external(index: &ModuleIndex, absolute: &[String]) -> ResolvedTarget {
    let first = &absolute[0];
    if !crate_known(index, first) {
        return ResolvedTarget::External;
    }
    match longest_module_prefix(index, absolute) {
        Some(module) => ResolvedTarget::Package {
            file: module_file(index, &module),
            module,
        },
        None => ResolvedTarget::Missing,
    }
}

fn module_file(index: &ModuleIndex, module: &str) -> Option<PathBuf> {
    index
        .modules
        .get(module)
        .and_then(|info| info.files.iter().next().cloned())
}

pub(crate) fn absolutize(
    index: &ModuleIndex,
    from_module: &str,
    segments: &[String],
) -> Option<Vec<String>> {
    if segments.is_empty() {
        return None;
    }
    let mut current = split_module_path(from_module);
    let crate_root = split_module_path(index.crate_root_of(from_module));
    match apply_use_prefix(index, from_module, segments, &mut current, &crate_root) {
        UsePrefix::Missing => None,
        UsePrefix::Raw => Some(segments.to_vec()),
        UsePrefix::Index(idx) => {
            current.extend(segments[idx..].iter().cloned());
            Some(current)
        }
    }
}

fn apply_use_prefix(
    index: &ModuleIndex,
    from_module: &str,
    segments: &[String],
    current: &mut Vec<String>,
    crate_root: &[String],
) -> UsePrefix {
    match segments[0].as_str() {
        "crate" => {
            *current = crate_root.to_vec();
            UsePrefix::Index(1)
        }
        "self" => UsePrefix::Index(1),
        "super" => apply_super_prefix(segments, current, crate_root.len()),
        other => apply_named_prefix(index, from_module, other, current),
    }
}

fn apply_super_prefix(
    segments: &[String],
    current: &mut Vec<String>,
    root_len: usize,
) -> UsePrefix {
    let mut idx = 0;
    while idx < segments.len() && segments[idx] == "super" {
        // Nothing lies above the root of a crate, not even for `foo::bin::foo`.
        if current.len() <= root_len {
            return UsePrefix::Missing;
        }
        current.pop();
        idx += 1;
    }
    UsePrefix::Index(idx)
}

fn apply_named_prefix(
    index: &ModuleIndex,
    from_module: &str,
    other: &str,
    current: &mut Vec<String>,
) -> UsePrefix {
    let child = format!("{from_module}::{other}");
    if index.modules.contains_key(&child) {
        current.push(other.to_string());
        return UsePrefix::Index(1);
    }
    if crate_known(index, other) {
        let root = crate_root_for_name(index, other).unwrap_or_else(|| other.to_string());
        *current = split_module_path(&root);
        return UsePrefix::Index(1);
    }
    UsePrefix::Raw
}

pub(crate) fn longest_module_prefix(index: &ModuleIndex, absolute: &[String]) -> Option<String> {
    for len in (1..=absolute.len()).rev() {
        let candidate = join_module_path(&absolute[..len]);
        if index.modules.contains_key(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn crate_known(index: &ModuleIndex, name: &str) -> bool {
    index.crate_names.contains(name)
        || index.modules.contains_key(name)
        || index.crate_roots.contains_key(name)
}

pub(crate) fn crate_root_for_name(index: &ModuleIndex, name: &str) -> Option<String> {
    if index.modules.contains_key(name) {
        return Some(name.to_string());
    }
    index
        .crate_roots
        .iter()
        .find(|(_, crate_name)| crate_name.as_str() == name)
        .map(|(root, _)| root.clone())
}

/// A module alias can be the first component of another import. Only a
/// reference to a module on that exact route can identify the dependency.
pub(crate) struct IndexedUses<'a> {
    aliases: HashMap<(&'a str, &'a str), Option<&'a PendingUse>>,
    index: &'a ModuleIndex,
    collected: &'a Collected,
    links: &'a dyn SourceLinks,
}

impl<'a> IndexedUses<'a> {
    pub(crate) fn new(
        index: &'a ModuleIndex,
        collected: &'a Collected,
        links: &'a dyn SourceLinks,
    ) -> Self {
        let mut aliases = HashMap::new();
        for pending in &collected.uses {
            let item = &pending.item;
            if item.wildcard || pending.ranges.is_empty() {
                continue;
            }
            let Some(name) = item.alias.as_ref().or_else(|| item.segments.last()) else {
                continue;
            };
            aliases
                .entry((pending.from_module.as_str(), name.as_str()))
                .and_modify(|v| *v = None)
                .or_insert(Some(pending));
        }
        Self {
            aliases,
            index,
            collected,
            links,
        }
    }

    pub(crate) fn target(&self, pending: &PendingUse) -> Option<ResolvedTarget> {
        let root = self.alias_root(pending)?;
        let module = self.segment(root, pending, false)?;
        Some(ResolvedTarget::Package {
            file: module_file(self.index, &module),
            module,
        })
    }

    /// Follow module renames back to a known root, then verify the
    /// intervening imports in order. A cycle can never establish a route.
    fn alias_root(&self, pending: &PendingUse) -> Option<String> {
        let mut name = pending.item.segments.first()?.as_str();
        let scope = pending.from_module.as_str();
        let mut hops = Vec::new();
        let mut seen = std::collections::HashSet::new();
        while seen.insert(name) {
            let alias = self.aliases.get(&(scope, name))?.as_ref()?;
            let path = absolutize(self.index, scope, &alias.item.segments)?;
            let module = join_module_path(&path);
            if self.index.modules.contains_key(&module) {
                return hops
                    .into_iter()
                    .rev()
                    .try_fold(module, |root, hop| self.segment(root, hop, true));
            }
            hops.push(*alias);
            name = alias.item.segments.first()?;
        }
        None
    }

    fn segment(&self, mut module: String, pending: &PendingUse, whole: bool) -> Option<String> {
        let parts = &pending.item.segments;
        let mut at = 0;
        for (i, part) in parts.iter().enumerate().skip(1) {
            let child = format!("{module}::{part}");
            if !self.index.modules.contains_key(&child) {
                break;
            }
            module = child;
            at = i;
        }
        if whole && at + 1 != parts.len() {
            return None;
        }
        let range = pending.ranges.get(at)?.clone();
        let site = Site::new(&pending.from_file, range);
        let definition = self.links.reference(&site, LinkUse::Import, true)?;
        if self.collected.modules.get(&definition) != Some(&module) {
            self.links.finish(
                LinkRequest::new(&site, LinkUse::Import, LinkQuestion::Definition, true),
                false,
            );
            return None;
        }
        Some(module)
    }
}
