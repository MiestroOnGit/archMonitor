//! Types of the project that carry data, such as records and enums. A dependency on
//! one is no dependency on a service.

use crate::plain::PlainTypes;
use archmonitor_plugin_api::{InjectionSite, LanguageFacts, Site, SourceLinks, TypeFact};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct DataTypes {
    declared: Vec<DataType>,
    sites: HashMap<Site, usize>,
}

struct DataType {
    name: String,
    /// The types inside it, which have to be data, too.
    parts: Vec<String>,
}

impl DataTypes {
    /// Adds a type by its simple name. `parts` is empty when the declaration alone
    /// tells that it is data, as for a record.
    pub fn declare(&mut self, name: &str, parts: Vec<String>) {
        self.declared.push(DataType {
            name: name.to_string(),
            parts,
        });
    }

    /// Also remember the declaration so a reference through an alias can find it.
    pub fn declare_at(&mut self, name: &str, parts: Vec<String>, site: Site) {
        self.sites.insert(site, self.declared.len());
        self.declare(name, parts);
    }

    /// Follow chains such as `using Opt = Plan; typedef Opt Settings;` in any
    /// file order. Only a verified declaration gains the identity of its target.
    pub fn link_aliases(&mut self, aliases: &[(Site, Site)], links: &dyn SourceLinks) {
        let mut by_target: HashMap<Site, Vec<&Site>> = HashMap::new();
        for (alias, name) in aliases {
            if let Some(target) = links.definition(name) {
                by_target.entry(target).or_default().push(alias);
            }
        }
        let mut pending: Vec<_> = by_target
            .keys()
            .filter_map(|target| Some((target.clone(), *self.sites.get(target)?)))
            .collect();
        while let Some((target, index)) = pending.pop() {
            for alias in by_target.remove(&target).into_iter().flatten() {
                self.sites.insert(alias.clone(), index);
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
        let names = self.names(plain, &facts.types);
        for (i, injection) in facts.injections.iter_mut().enumerate() {
            let mut sites = sites.get(i).into_iter().flatten();
            injection.collaborators.retain(|ty| {
                let site = sites.next().and_then(Option::as_ref);
                !self.is_data_at(plain, &names, ty, links, site)
            });
            injection.collaborator_count = injection.collaborators.len() as u32;
        }
        facts
            .injections
            .retain(|it| it.site != InjectionSite::Field || it.collaborator_count > 0);
    }

    fn is_data_at(
        &self,
        plain: &PlainTypes,
        names: &HashSet<&str>,
        ty: &str,
        links: Option<&dyn SourceLinks>,
        site: Option<&Site>,
    ) -> bool {
        let Some((links, site)) = links.zip(site.filter(|s| s.bytes.len() == ty.len())) else {
            return plain.holds_data(ty, names);
        };
        plain.holds_data_by(ty, |offset, name| {
            let start = site.bytes.start + offset;
            let token = Site::new(&site.file, start..start + name.len());
            let Some(target) = links.definition(&token) else {
                return names.contains(name).then_some(true);
            };
            Some(self.sites.get(&target).is_some_and(|&at| {
                self.declared[at]
                    .parts
                    .iter()
                    .all(|part| is_data(plain, part, names))
            }))
        })
    }

    /// The names that only stand for data. A name that another type shares is not
    /// one of them, because nothing here tells which of the two is meant.
    fn names(&self, plain: &PlainTypes, types: &[TypeFact]) -> HashSet<&str> {
        let mut others: HashMap<&str, usize> = HashMap::new();
        for ty in types {
            *others.entry(&ty.name).or_default() += 1;
        }
        for ty in &self.declared {
            let count = others.entry(&ty.name).or_default();
            *count = count.saturating_sub(1);
        }
        let mut names: HashSet<&str> = self
            .declared
            .iter()
            .map(|ty| ty.name.as_str())
            .filter(|name| others[name] == 0)
            .collect();
        // Dropping one name can tell that a type which contains it is no data, either.
        loop {
            let holds_more = |ty: &&DataType| {
                names.contains(ty.name.as_str())
                    && !ty.parts.iter().all(|part| is_data(plain, part, &names))
            };
            let dropped: Vec<&DataType> = self.declared.iter().filter(holds_more).collect();
            if dropped.is_empty() {
                return names;
            }
            for ty in dropped {
                names.remove(ty.name.as_str());
            }
        }
    }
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
}
