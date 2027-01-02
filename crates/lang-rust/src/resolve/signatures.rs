//! Never guess the target of a public type from its short name alone.
use crate::index::ModuleIndex;
use crate::paths::signatures::{Reference, Signatures};
use crate::pending::Collected;
use crate::uses::absolutize;
use archmonitor_plugin_api::{ItemUse, LanguageFacts, SourceLinks, TypeFact};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn resolve(
    index: &ModuleIndex,
    collected: &Collected,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    if index.crate_roots.len() < 2 {
        return;
    }
    let names = &collected.signatures;
    let mut types = BTreeMap::<&str, Vec<&TypeFact>>::new();
    for ty in collected.types.iter().filter(|ty| !ty.is_nested) {
        types.entry(&ty.qualified_name).or_default().push(ty);
    }
    let resolver = Resolver {
        index,
        names,
        types,
    };
    let mut seen = BTreeSet::new();
    for reference in &names.uses {
        if !resolver.exported(reference) {
            continue;
        }
        let indexed = || {
            let declaration = links?.definition(&reference.site)?;
            collected
                .types
                .get(*collected.declarations.get(&declaration)?)
        };
        let target = resolver.lookup(&reference.module, &reference.path, 0);
        let Some(ty) = target.ok().flatten().or_else(indexed) else {
            if target.is_err() {
                facts.sites.uncertain_signatures.push((
                    ModuleIndex::package_id(&reference.module),
                    reference.site.file.clone(),
                    reference.line,
                    format!("ambiguous public type {}", reference.path.join("::")),
                ));
            }
            continue;
        };
        if index.crate_root_of(&reference.module) == index.crate_root_of(&ty.qualified_name) {
            continue;
        }
        if !seen.insert((&reference.site.file, reference.line, &ty.id)) {
            continue;
        }
        let item = ItemUse {
            from: ModuleIndex::package_id(&reference.module),
            file: reference.site.file.clone(),
            line: reference.line,
            name: ty.qualified_name.clone(),
            declaration: ty.file.clone(),
            declared_at: ty.line,
        };
        facts.sites.signatures.push((ty.package_id.clone(), item));
    }
}

struct Resolver<'a> {
    index: &'a ModuleIndex,
    names: &'a Signatures,
    types: BTreeMap<&'a str, Vec<&'a TypeFact>>,
}

impl<'a> Resolver<'a> {
    fn exported(&self, reference: &Reference) -> bool {
        if reference
            .owner
            .as_ref()
            .is_some_and(|name| !self.names.visible.contains(name))
        {
            return false;
        }
        let mut module = reference.module.as_str();
        let root = self.index.crate_root_of(module);
        while module != root {
            if !self.names.visible.contains(module) {
                return false;
            }
            let Some((owner, _)) = module.rsplit_once("::") else {
                return false;
            };
            module = owner;
        }
        true
    }

    fn lookup(&self, module: &str, path: &[String], depth: u8) -> Result<Option<&'a TypeFact>, ()> {
        if depth > 24 {
            return Err(());
        }
        let Some(name) = path.first() else {
            return Ok(None);
        };
        let local = format!("{module}::{name}");
        if let Some(candidates) = self.names.aliases.get(&local) {
            let [alias] = candidates.as_slice() else {
                return Err(());
            };
            let full = [alias.as_slice(), &path[1..]].concat();
            return self.lookup(module, &full, depth + 1);
        }
        if path.len() == 1 {
            if self.types.contains_key(local.as_str()) {
                return self.exact(&local);
            }
            return self.glob_target(module, name);
        }
        let Some(path) = absolutize(self.index, module, path) else {
            return Ok(None);
        };
        let full = path.join("::");
        if self.names.aliases.contains_key(&full) {
            let Some((owner, name)) = full.rsplit_once("::") else {
                return Ok(None);
            };
            return self.lookup(owner, &[name.to_string()], depth + 1);
        }
        self.exact(&full)
    }

    fn glob_target(&self, module: &str, name: &str) -> Result<Option<&'a TypeFact>, ()> {
        let Some(globs) = self.names.globs.get(module) else {
            return Ok(None);
        };
        let mut matches = Vec::new();
        for prefix in globs {
            let Some(parts) = absolutize(self.index, module, prefix) else {
                continue;
            };
            let key = format!("{}::{name}", parts.join("::"));
            matches.extend(self.exact(&key)?);
        }
        match matches.as_slice() {
            [] => Ok(None),
            [one] if globs.len() == 1 => Ok(Some(one)),
            _ => Err(()),
        }
    }

    fn exact(&self, name: &str) -> Result<Option<&'a TypeFact>, ()> {
        match self.types.get(name).map(Vec::as_slice) {
            None => Ok(None),
            Some([only]) => Ok(Some(only)),
            _ => Err(()),
        }
    }
}
