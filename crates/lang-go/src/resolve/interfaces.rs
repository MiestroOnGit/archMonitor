use super::{package_id, ImportResolver, PendingFile};
use archmonitor_plugin_api::{GoFact, GoSite, LanguageFacts, TypeKind};
use std::collections::HashMap;

pub(super) fn record(resolver: &ImportResolver, files: &[PendingFile], facts: &mut LanguageFacts) {
    let mut kinds = HashMap::new();
    for file in files {
        for ty in file.types.iter().filter(|ty| !ty.fact.is_nested) {
            let key = file.key(&ty.fact.name);
            kinds
                .entry(key)
                .and_modify(|kind| *kind = None)
                .or_insert(Some(ty.fact.kind));
        }
    }
    for file in files {
        for (ty, line) in &file.qualified {
            let Some(key) = resolver.project_type(file, ty) else {
                continue;
            };
            if key.0 != file.package && kinds.get(&key) == Some(&Some(TypeKind::Interface)) {
                facts.go.push(GoFact {
                    package: package_id(&file.package),
                    file: file.path.clone(),
                    line: *line,
                    site: GoSite::Interface {
                        owner: package_id(&key.0),
                        name: key.1,
                    },
                });
            }
        }
    }
}
