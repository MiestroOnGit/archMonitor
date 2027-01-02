use super::{finding, import_rule, ArchGraph, Finding, PolicyIndex};
use crate::report::RelatedLocation;
use archmonitor_plugin_api::ItemUse;

pub(super) fn restricted(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    item: &ItemUse,
) -> Option<Finding> {
    let from = graph.packages.get(&item.from)?;
    let policy = import_rule(policies, from, &item.file, "no_internal_imports")?;
    if !policy.params.rust_crate_items {
        return None;
    }
    let mut found = finding(
        &policy.id,
        policy.severity,
        format!(
            "{} uses pub(crate) item {} outside its module",
            from.name, item.name
        ),
        Some(item.file.clone()),
        Some(item.line),
        Some(from.name.clone()),
        None,
    );
    found.related.push(RelatedLocation {
        file: item.declaration.clone(),
        line: Some(item.declared_at),
        message: format!("{} is declared pub(crate) here", item.name),
    });
    Some(found)
}

pub(crate) fn coverage(graph: &ArchGraph, policies: &PolicyIndex, notes: &mut Vec<String>) {
    let mut missing = std::collections::BTreeSet::new();
    let views = graph.projections.iter().map(|view| &view.graph);
    let whole = graph.projections.is_empty().then_some(graph);
    for view in views.chain(whole) {
        let restricted = view.uncertain_items.iter().map(|entry| (false, entry));
        let signatures = view.uncertain_signatures.iter().map(|entry| (true, entry));
        for (signature, (from, file, line, reason)) in restricted.chain(signatures) {
            let Some(pkg) = view.packages.get(from) else {
                continue;
            };
            let Some(rule) = import_rule(policies, pkg, file, "no_internal_imports") else {
                continue;
            };
            let enabled = if signature {
                rule.params.rust_public_signatures
            } else {
                rule.params.rust_crate_items
            };
            if enabled {
                missing.insert(format!("{}:{line}: {reason}", file.display()));
            }
        }
    }
    notes.extend(missing);
}

pub(super) fn signature(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    target: &archmonitor_plugin_api::PackageId,
    item: &ItemUse,
) -> Option<Finding> {
    let from = graph.packages.get(&item.from)?;
    let policy = import_rule(policies, from, &item.file, "no_internal_imports")?;
    if !policy.params.rust_public_signatures {
        return None;
    }
    let target = graph.packages.get(target)?;
    let names = super::internal_names_for(&target.language, &policies.for_package(target));
    if !super::name_matches_internal(&target.name, &names)
        && !super::path_has_internal_name(&item.declaration, &names)
    {
        return None;
    }
    let mut found = finding(
        &policy.id,
        policy.severity,
        format!(
            "{} exposes another crate's internal type {} in a public signature",
            from.name, item.name
        ),
        Some(item.file.clone()),
        Some(item.line),
        Some(from.name.clone()),
        None,
    );
    found.related.push(RelatedLocation {
        file: item.declaration.clone(),
        line: Some(item.declared_at),
        message: format!("{} is declared here", item.name),
    });
    Some(found)
}
