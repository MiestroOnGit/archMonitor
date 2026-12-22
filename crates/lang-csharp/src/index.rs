use crate::syntax::is_bcl_or_external_prefix;
use archmonitor_plugin_api::{LanguageFacts, TypeFact};
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex {
    types: Vec<TypeFact>,
    by_qualified: HashMap<String, Vec<usize>>,
    pub(crate) packages: HashSet<String>,
}

impl TypeIndex {
    pub(crate) fn new(facts: &LanguageFacts) -> Self {
        let mut by_qualified: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, ty) in facts.types.iter().enumerate() {
            by_qualified
                .entry(ty.qualified_name.clone())
                .or_default()
                .push(idx);
        }
        let packages = facts
            .packages
            .iter()
            .map(|package| package.name.clone())
            .collect();
        Self {
            types: facts.types.clone(),
            by_qualified,
            packages,
        }
    }

    pub(crate) fn unique_qualified(&self, name: &str) -> Option<&TypeFact> {
        let matches = self.by_qualified.get(name)?;
        if matches.len() == 1 {
            Some(&self.types[matches[0]])
        } else {
            None
        }
    }

    /// The project type named by the longest leading part of a dotted name.
    /// At least one dot must remain, because a bare name says nothing about
    /// its package.
    pub(crate) fn longest_qualified_prefix(&self, name: &str) -> Option<&TypeFact> {
        let mut candidate = name;
        while candidate.contains('.') {
            // Two source trees may declare the same type. Either one gives the
            // package, which is all that a dependency needs.
            if let Some(first) = self.by_qualified.get(candidate).and_then(|all| all.first()) {
                return Some(&self.types[*first]);
            }
            candidate = candidate.rsplit_once('.')?.0;
        }
        None
    }

    pub(crate) fn types_in_package(&self, package: &str, simple: &str) -> Vec<&TypeFact> {
        self.types
            .iter()
            .filter(|ty| {
                ty.name == simple && ty.parent_type.is_none() && package_of_type(ty) == package
            })
            .collect()
    }
}

pub(crate) fn unique_qualified(types: &[TypeFact], name: &str) -> Option<TypeFact> {
    let matches: Vec<_> = types
        .iter()
        .filter(|ty| ty.qualified_name == name)
        .cloned()
        .collect();
    if matches.len() == 1 {
        matches.into_iter().next()
    } else {
        None
    }
}

pub(crate) fn is_external_import(path: &str, index: &TypeIndex) -> bool {
    if is_bcl_or_external_prefix(path) {
        return true;
    }
    !is_project_looking(path, index)
}

fn is_project_looking(path: &str, index: &TypeIndex) -> bool {
    if index.packages.iter().any(|package| {
        !package.is_empty()
            && (path == package
                || path.starts_with(&format!("{package}."))
                || package.starts_with(&format!("{path}.")))
    }) {
        return true;
    }
    let import_root = path.split('.').next().unwrap_or(path);
    index.packages.iter().any(|package| {
        package
            .split('.')
            .next()
            .is_some_and(|root| !root.is_empty() && root == import_root)
    })
}

pub(crate) fn package_of_type(ty: &TypeFact) -> &str {
    ty.package_id
        .as_str()
        .strip_prefix("csharp:")
        .unwrap_or(ty.package_id.as_str())
}
