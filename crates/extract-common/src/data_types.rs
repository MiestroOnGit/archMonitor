//! Types of the project that carry data, such as records and enums. A dependency on
//! one is no dependency on a service.

use crate::plain::PlainTypes;
use archmonitor_plugin_api::{InjectionSite, LanguageFacts, Site, SourceLinks, TypeFact};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct DataTypes {
    declared: Vec<DataType>,
    sites: HashMap<Site, usize>,
    aliases: HashMap<PathBuf, HashSet<String>>,
}

#[derive(Default)]
struct DataType {
    name: String,
    /// The types inside it, which have to be data, too.
    parts: Vec<String>,
    sites: Vec<Option<Site>>,
    /// Inherited data only counts when the index verifies every base.
    inherited: bool,
}

impl DataTypes {
    /// Adds a type by its simple name. `parts` is empty when the declaration alone
    /// tells that it is data, as for a record.
    pub fn declare(&mut self, name: &str, parts: Vec<String>) {
        self.declared.push(DataType {
            name: name.to_string(),
            parts,
            ..DataType::default()
        });
    }

    /// Also remember the declaration so a reference through an alias can find it.
    pub fn declare_at(&mut self, name: &str, parts: Vec<String>, site: Site) {
        self.sites.insert(site, self.declared.len());
        self.declare(name, parts);
    }

    /// Keep each member's original span so its type can itself refer to an alias.
    pub fn declare_with_parts(
        &mut self,
        name: &str,
        parts: Vec<(String, Option<Site>)>,
        site: Site,
    ) {
        self.sites.insert(site, self.declared.len());
        let (parts, sites) = parts.into_iter().unzip();
        self.declared.push(DataType {
            name: name.to_string(),
            parts,
            sites,
            inherited: false,
        });
    }

    /// The caller verified each base and included it among the members.
    /// Keep these out of the name-only fallback to preserve source resolution.
    pub fn declare_inherited(&mut self, parts: Vec<(String, Option<Site>)>, site: Site) {
        self.sites.insert(site, self.declared.len());
        let (parts, sites) = parts.into_iter().unzip();
        self.declared.push(DataType {
            parts,
            sites,
            inherited: true,
            ..DataType::default()
        });
    }

    /// Joined declarations carry data only when every part does. Keep the
    /// originals for the source-only name lookup and combine their indexed fields.
    pub fn merge_parts(&mut self, sites: &[Site]) {
        let Some(first) = sites.first() else { return };
        let mut fields = Vec::new();
        for site in sites {
            let Some(&index) = self.sites.get(site) else {
                self.sites.remove(first);
                return;
            };
            let part = &self.declared[index];
            fields.extend(
                part.parts
                    .iter()
                    .cloned()
                    .enumerate()
                    .map(|(i, ty)| (ty, part.sites.get(i).cloned().flatten())),
            );
        }
        self.declare_inherited(fields, first.clone());
    }

    /// A reference to a local alias needs the declaration to classify its target.
    pub fn note_alias(&mut self, file: &Path, name: &str) {
        self.aliases
            .entry(file.to_path_buf())
            .or_default()
            .insert(name.to_owned());
    }

    pub fn has_alias(&self, file: &Path, name: &str) -> bool {
        self.aliases
            .get(file)
            .is_some_and(|names| names.contains(name))
    }

    /// Follow chains such as `using Opt = Plan; typedef Opt Settings;` in any
    /// file order. Only a verified declaration gains the identity of its target.
    pub fn link_aliases(&mut self, aliases: &[(Site, Site)], links: &dyn SourceLinks) {
        Self::include_aliases(&mut self.sites, aliases, links);
    }

    /// Use the same verified names for contract and data declarations.
    pub fn include_aliases<T: Copy>(
        sites: &mut HashMap<Site, T>,
        aliases: &[(Site, Site)],
        links: &dyn SourceLinks,
    ) {
        let mut by_target: HashMap<Site, Vec<&Site>> = HashMap::new();
        for (alias, name) in aliases {
            if let Some(target) = links.definition(name) {
                by_target.entry(target).or_default().push(alias);
            }
        }
        let mut pending: Vec<_> = by_target
            .keys()
            .filter_map(|target| Some((target.clone(), *sites.get(target)?)))
            .collect();
        while let Some((target, index)) = pending.pop() {
            for alias in by_target.remove(&target).into_iter().flatten() {
                sites.insert(alias.clone(), index);
                pending.push((alias.clone(), index));
            }
        }
    }

    /// Leaves out the collaborators whose type carries data: `Status` or
    /// `List<Order>`, but not `Map<Status, Handler>`.
    pub fn drop_collaborators(&self, plain: &PlainTypes, facts: &mut LanguageFacts) {
        self.drop_indexed(plain, facts, None, &[]);
    }

    /// Each injection has one optional source span per collaborator, in order.
    /// The span covers the full label as written, including wrappers.
    pub fn drop_indexed(
        &self,
        plain: &PlainTypes,
        facts: &mut LanguageFacts,
        links: Option<&dyn SourceLinks>,
        sites: &[Vec<Option<Site>>],
    ) {
        let is_data = self.filter(plain, &facts.types, links);
        for (i, injection) in facts.injections.iter_mut().enumerate() {
            let mut sites = sites.get(i).into_iter().flatten();
            injection.collaborators.retain(|ty| {
                let site = sites.next().and_then(Option::as_ref);
                !is_data(ty, site)
            });
            injection.collaborator_count = injection.collaborators.len() as u32;
        }
        facts
            .injections
            .retain(|it| it.site != InjectionSite::Field || it.collaborator_count > 0);
    }

    /// Compute the classification once for all injections of a language.
    pub fn filter<'a>(
        &'a self,
        plain: &'a PlainTypes,
        types: &[TypeFact],
        links: Option<&'a dyn SourceLinks>,
    ) -> impl Fn(&str, Option<&Site>) -> bool + 'a {
        let names = self.names(plain, types);
        let data = links.map(|links| self.indexed(plain, &names, links));
        move |ty, site| self.is_data_at(plain, &names, ty, links.zip(data.as_deref()), site)
    }

    fn is_data_at(
        &self,
        plain: &PlainTypes,
        names: &HashSet<&str>,
        ty: &str,
        indexed: Option<(&dyn SourceLinks, &[bool])>,
        site: Option<&Site>,
    ) -> bool {
        let Some(((links, data), site)) = indexed.zip(site.filter(|s| s.bytes.len() == ty.len()))
        else {
            return plain.holds_data(ty, names);
        };
        plain.holds_data_by(ty, false, |offset, name| {
            let start = site.bytes.start + offset;
            let token = Site::new(&site.file, start..start + name.len());
            let found = if self.has_alias(&token.file, name) {
                links.project_data(&token)
            } else {
                links.reference(&token, archmonitor_plugin_api::LinkUse::Injection, false)
            };
            let Some(target) = found else {
                return names.contains(name).then_some(true);
            };
            Some(self.sites.get(&target).is_some_and(|&at| data[at]))
        })
    }

    /// Propagate from verified data declarations to the types that contain them.
    /// Mutual references alone cannot prove that either declaration is data.
    fn indexed(
        &self,
        plain: &PlainTypes,
        names: &HashSet<&str>,
        links: &dyn SourceLinks,
    ) -> Vec<bool> {
        let mut ready = Vec::new();
        let mut needed = vec![0; self.declared.len()];
        let mut parents = vec![Vec::new(); self.declared.len()];
        for (id, ty) in self.declared.iter().enumerate() {
            let Some(children) = self.children(ty, plain, names, links) else {
                continue;
            };
            needed[id] = children.len();
            if children.is_empty() {
                ready.push(id);
            }
            for child in children {
                parents[child].push(id);
            }
        }
        propagate(needed, parents, ready)
    }

    fn children(
        &self,
        ty: &DataType,
        plain: &PlainTypes,
        names: &HashSet<&str>,
        links: &dyn SourceLinks,
    ) -> Option<Vec<usize>> {
        let mut children = Vec::new();
        let valid = ty.parts.iter().enumerate().all(|(i, part)| {
            let site = ty.sites.get(i).and_then(Option::as_ref);
            let Some(site) = site.filter(|s| s.bytes.len() == part.len()) else {
                return is_data(plain, part, names);
            };
            plain.holds_data_by(part, true, |offset, name| {
                let start = site.bytes.start + offset;
                let token = Site::new(&site.file, start..start + name.len());
                match links.reference(&token, archmonitor_plugin_api::LinkUse::Injection, false) {
                    None => names.contains(name).then_some(true),
                    Some(target) => Some(push_child(&mut children, self.sites.get(&target))),
                }
            })
        });
        valid.then_some(children)
    }

    /// The names that only stand for data. A name that another type shares is not
    /// one of them, because nothing here tells which of the two is meant.
    fn names(&self, plain: &PlainTypes, types: &[TypeFact]) -> HashSet<&str> {
        let mut others: HashMap<&str, usize> = HashMap::new();
        for ty in types {
            *others.entry(&ty.name).or_default() += 1;
        }
        let source = self.declared.iter().filter(|ty| !ty.inherited);
        for ty in source.clone() {
            let count = others.entry(&ty.name).or_default();
            *count = count.saturating_sub(1);
        }
        let mut names: HashSet<&str> = source
            .clone()
            .map(|ty| ty.name.as_str())
            .filter(|name| others[name] == 0)
            .collect();
        // Dropping one name can tell that a type which contains it is no data, either.
        loop {
            let holds_more = |ty: &&DataType| {
                names.contains(ty.name.as_str())
                    && !ty.parts.iter().all(|part| is_data(plain, part, &names))
            };
            let dropped: Vec<&DataType> = source.clone().filter(holds_more).collect();
            if dropped.is_empty() {
                return names;
            }
            for ty in dropped {
                names.remove(ty.name.as_str());
            }
        }
    }
}

fn push_child(children: &mut Vec<usize>, found: Option<&usize>) -> bool {
    if let Some(&child) = found {
        children.push(child);
    }
    found.is_some()
}

fn propagate(mut needed: Vec<usize>, parents: Vec<Vec<usize>>, mut ready: Vec<usize>) -> Vec<bool> {
    let mut data = vec![false; needed.len()];
    while let Some(id) = ready.pop() {
        data[id] = true;
        for &parent in &parents[id] {
            needed[parent] -= 1;
            if needed[parent] == 0 {
                ready.push(parent);
            }
        }
    }
    data
}

fn is_data(plain: &PlainTypes, part: &str, names: &HashSet<&str>) -> bool {
    plain.holds(part) || plain.holds_data(part, names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use archmonitor_plugin_api::{InjectionFact, TypeId};
    use std::path::{Path, PathBuf};

    struct Links;

    impl SourceLinks for Links {
        fn definition(&self, site: &Site) -> Option<Site> {
            match site.bytes.start {
                5 => Some(Site::new(Path::new("values"), 0..5)),
                15 => Some(Site::new(Path::new("services"), 0..5)),
                25 => Some(Site::new(Path::new("options"), 0..7)),
                _ => None,
            }
        }
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
    }

    #[test]
    fn an_alias_inside_a_wrapper_and_a_service_with_a_data_name() {
        let mut types = DataTypes::default();
        types.declare_at("Order", vec![], Site::new(Path::new("values"), 0..5));
        let plain = PlainTypes {
            values: &[],
            wrappers: &["List"],
        };
        let mut facts = LanguageFacts::default();
        facts.injections.push(InjectionFact {
            type_id: TypeId("app".into()),
            site: InjectionSite::Constructor,
            file: "app".into(),
            line: 1,
            collaborators: vec!["List<Item>".into(), "Order".into(), "Logger".into()],
            collaborator_count: 3,
        });
        let at = |range| Some(Site::new(Path::new("app"), range));
        let sites = [vec![at(0..10), at(15..20), None]];
        types.drop_indexed(&plain, &mut facts, Some(&Links), &sites);
        assert_eq!(facts.injections[0].collaborators, ["Order", "Logger"]);
        assert_eq!(facts.injections[0].collaborator_count, 2);
    }

    #[test]
    fn a_member_alias_can_reach_data_a_service_or_an_unproven_cycle() {
        let plain = PlainTypes {
            values: &[],
            wrappers: &["List"],
        };
        let parameter = Site::new(Path::new("app"), 25..32);
        for (offset, expected) in [(0, true), (10, false), (20, false), (30, false)] {
            let mut types = DataTypes::default();
            let site = Site::new(Path::new("options"), offset..offset + 10);
            types.declare_with_parts(
                "Options",
                vec![("List<Item>".into(), Some(site))],
                Site::new(Path::new("options"), 0..7),
            );
            types.declare_at("Order", vec![], Site::new(Path::new("values"), 0..5));
            let check = types.filter(&plain, &[], Some(&Links));
            assert_eq!(check("Options", Some(&parameter)), expected);
        }
    }
}
