use crate::index::ModuleIndex;
use crate::pending::Collected;
use crate::uses::absolutize;
use archmonitor_plugin_api::{ItemUse, LanguageFacts};
use std::collections::BTreeSet;

pub(crate) fn resolve(index: &ModuleIndex, collected: &Collected, facts: &mut LanguageFacts) {
    let visibility = &collected.visibility;
    if visibility.declarations.is_empty() {
        return;
    }
    let mut seen = BTreeSet::new();
    for item in collected.uses.iter().chain(&collected.qualified_uses) {
        let from = &item.from_module;
        let Some(path) = absolutize(index, from, &item.item.segments) else {
            continue;
        };
        let mut candidate = path.join("::");
        if index.crate_root_of(from) != index.crate_root_of(&candidate) {
            continue;
        }
        while let Some((parent, _)) = candidate.rsplit_once("::") {
            if parent == from || candidate == *from || from.starts_with(&format!("{candidate}::")) {
                break;
            }
            if visibility.ambiguous.contains(&candidate) {
                facts.sites.uncertain_items.push((
                    ModuleIndex::package_id(from),
                    item.from_file.clone(),
                    item.line,
                    format!("ambiguous pub(crate) declaration of {candidate}"),
                ));
                break;
            }
            if let Some((file, line)) = visibility
                .declarations
                .get(&candidate)
                .filter(|_| seen.insert((&item.from_file, item.line, candidate.clone())))
            {
                facts.sites.crate_items.push(ItemUse {
                    from: ModuleIndex::package_id(from),
                    file: item.from_file.clone(),
                    line: item.line,
                    name: candidate,
                    declaration: file.clone(),
                    declared_at: *line,
                });
                break;
            }
            candidate.truncate(parent.len());
        }
    }
}
