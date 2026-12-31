//! The project class that a name in a file stands for.
//!
//! Classes are found by name and imports by file through tables that are
//! filled once, so a lookup does not read every class and import of the project.

use crate::pending::Pending;
use crate::syntax::resolve_alias;
use archmonitor_plugin_api::{
    EdgeFact, LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks, TypeFact,
    TypeId,
};
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct TypeLookup<'a> {
    types: &'a [TypeFact],
    pending: &'a Pending,
    /// Positions in `types`, in rising order.
    by_name: HashMap<&'a str, Vec<usize>>,
    by_qualified_name: HashMap<&'a str, Vec<usize>>,
    by_site: HashMap<&'a Site, &'a TypeId>,
    /// The imports of each file, in the order of the file.
    edges_from: HashMap<&'a Path, Vec<&'a EdgeFact>>,
}

impl<'a> TypeLookup<'a> {
    pub(crate) fn new(facts: &'a LanguageFacts, pending: &'a Pending) -> Self {
        let mut lookup = Self {
            types: &facts.types,
            pending,
            by_name: HashMap::new(),
            by_qualified_name: HashMap::new(),
            by_site: pending
                .declarations
                .iter()
                .chain(&pending.alias_classes)
                .map(|(site, id)| (site, id))
                .collect(),
            edges_from: HashMap::new(),
        };
        for (position, ty) in facts.types.iter().enumerate() {
            let named = lookup.by_name.entry(&ty.name).or_default();
            named.push(position);
            let qualified = lookup.by_qualified_name.entry(&ty.qualified_name);
            qualified.or_default().push(position);
        }
        for edge in &facts.edges {
            let imports = lookup.edges_from.entry(&edge.from_file).or_default();
            imports.push(edge);
        }
        lookup
    }

    pub(crate) fn declaration(&self, site: &Site) -> Option<&TypeId> {
        self.by_site.get(site).copied()
    }

    pub(crate) fn lookup_type(
        &self,
        file: &Path,
        base: &str,
        reference: Option<(&dyn SourceLinks, &Site)>,
    ) -> Option<TypeId> {
        let aliases = self.pending.aliases.get(file);
        let resolved = aliases
            .map(|map| resolve_alias(base, map))
            .unwrap_or_else(|| base.to_string());
        let simple = resolved.rsplit('.').next().unwrap_or(&resolved);
        let candidates = self.matching_types(simple, &resolved, base);
        if let Some((links, site)) = reference {
            let exact = self.exact_binding(file, &resolved, &candidates);
            if let Some(ty) = exact {
                return Some(ty.id.clone());
            }
            let local = candidates.len() > 1 || self.pending.data_types.has_alias(file, base);
            let request = LinkRequest::new(site, LinkUse::Type, LinkQuestion::Definition, local);
            let target = links.probe(request).unique();
            let id = target.as_ref().and_then(|t| self.declaration(t));
            links.finish(request, id.is_some());
            if let Some(id) = id {
                return Some(id.clone());
            }
        }
        if candidates.is_empty() {
            return None;
        }
        if let Some(same_file) = candidates.iter().find(|ty| ty.file == file) {
            return Some(same_file.id.clone());
        }
        let name = BaseName {
            resolved: &resolved,
            base,
            simple,
        };
        if let Some(id) = self.lookup_via_edge(file, &name, &candidates) {
            return Some(id);
        }
        unique_or_same_dir(candidates, file)
    }

    /// A matching last name in an unrelated import or the current file is only a
    /// fallback. A declaration in the named module has priority over the index.
    fn exact_binding(
        &self,
        file: &Path,
        resolved: &str,
        candidates: &[&'a TypeFact],
    ) -> Option<&'a TypeFact> {
        let local = candidates
            .iter()
            .find(|ty| ty.file == file && ty.qualified_name == resolved);
        if let Some(ty) = local {
            return Some(ty);
        }
        let (module, name) = resolved.rsplit_once('.')?;
        let imports = self.edges_from.get(file)?;
        let edge = imports
            .iter()
            .find(|edge| edge.raw_target.trim_start_matches('.') == module)?;
        let target = edge.to_file.as_deref()?;
        candidates
            .iter()
            .copied()
            .find(|ty| ty.file == target && ty.qualified_name == name)
    }

    /// The classes with this name, in the order of their declarations.
    fn matching_types(&self, simple: &str, resolved: &str, base: &str) -> Vec<&'a TypeFact> {
        let mut positions: Vec<usize> = Vec::new();
        positions.extend(self.by_name.get(simple).into_iter().flatten());
        positions.extend(self.by_qualified_name.get(resolved).into_iter().flatten());
        positions.extend(self.by_qualified_name.get(base).into_iter().flatten());
        positions.sort_unstable();
        positions.dedup();
        let types = self.types;
        positions.into_iter().map(|at| &types[at]).collect()
    }

    fn lookup_via_edge(
        &self,
        file: &Path,
        name: &BaseName<'_>,
        candidates: &[&TypeFact],
    ) -> Option<TypeId> {
        let imports = self.edges_from.get(file)?;
        let edge = imports
            .iter()
            .find(|edge| edge_matches_base(edge, name, candidates))?;
        let path = edge.to_file.as_ref()?;
        candidates
            .iter()
            .find(|ty| ty.file == *path)
            .map(|ty| ty.id.clone())
    }
}

/// A base as it is written, without its alias, and its last part.
struct BaseName<'a> {
    resolved: &'a str,
    base: &'a str,
    simple: &'a str,
}

fn edge_matches_base(edge: &EdgeFact, name: &BaseName<'_>, candidates: &[&TypeFact]) -> bool {
    if edge.raw_target == name.resolved || edge.raw_target == name.base {
        return true;
    }
    edge.to_file
        .as_ref()
        .map(|path| {
            candidates
                .iter()
                .any(|ty| ty.file == *path && ty.name == name.simple)
        })
        .unwrap_or(false)
}

fn unique_or_same_dir(mut candidates: Vec<&TypeFact>, file: &Path) -> Option<TypeId> {
    if candidates.len() == 1 {
        return Some(candidates.remove(0).id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}
