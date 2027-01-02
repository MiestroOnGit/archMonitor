use crate::graph::{configurations::assignments::Assignment, ArchGraph};
use crate::policy::PolicyIndex;
use crate::report::{Finding, RelatedLocation};
use crate::rules::{
    support::{finding, language_path_rule},
    Rule,
};
use archmonitor_plugin_api::{BuildModule, LanguageId, NamespaceFact};
use std::collections::HashMap;
use std::path::Path;

pub struct NamespaceMatchesFolders;

impl Rule for NamespaceMatchesFolders {
    fn id(&self) -> &'static str {
        "namespace_matches_folders"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if graph.modules.is_empty() {
            return vec![];
        }
        graph.by_build_named(|view, names| {
            compare_namespaces(&graph.modules, &view.namespaces, names, policies)
        })
    }
}

fn compare_namespaces(
    modules: &[BuildModule],
    sites: &[NamespaceFact],
    names: &[String],
    policies: &PolicyIndex,
) -> Vec<Finding> {
    let mut declarations = HashMap::<_, Vec<_>>::new();
    for site in sites {
        declarations.entry(&site.file).or_default().push(site);
    }
    let mut findings = vec![];
    let files = modules
        .iter()
        .flat_map(|project| project.owners.iter().map(move |file| (project, file)));
    for (project, file) in files {
        let Some(sites) = declarations.get(file) else {
            continue;
        };
        let Some(expected) = expected_namespace(project, file) else {
            continue;
        };
        let Some(builds) = active_owners(project, file, names, policies) else {
            continue;
        };
        let found = sites
            .iter()
            .filter(|s| s.name != expected)
            .filter_map(|s| violation(project, s, &expected, policies, &builds));
        findings.extend(found);
    }
    findings
}

// The owner list already excludes files absent from every build. A namespace
// guarded by #if must also belong to the project in this particular build.
fn active_owners(
    project: &BuildModule,
    file: &Path,
    names: &[String],
    policies: &PolicyIndex,
) -> Option<Vec<String>> {
    let named = &policies.config().raw.build_configurations;
    let Some(condition) = project
        .owner_conditions
        .get(file)
        .filter(|_| !named.is_empty())
    else {
        return Some(vec![]);
    };
    let active: Vec<_> = named
        .iter()
        .filter(|(name, _)| names.is_empty() || names.contains(name))
        .filter(|(_, config)| Assignment::named(config).matches(condition) == Ok(true))
        .map(|(name, _)| name.clone())
        .collect();
    (!active.is_empty()).then_some(active)
}

fn expected_namespace(project: &BuildModule, file: &Path) -> Option<String> {
    let root = project.root_namespace.as_deref()?;
    let folder = file
        .parent()?
        .strip_prefix(project.manifest.parent()?)
        .ok()?;
    let parts = std::iter::once(root).chain(folder.iter().filter_map(|part| part.to_str()));
    Some(
        parts
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join("."),
    )
}

fn violation(
    project: &BuildModule,
    site: &NamespaceFact,
    expected: &str,
    policies: &PolicyIndex,
    builds: &[String],
) -> Option<Finding> {
    let id = NamespaceMatchesFolders.id();
    let rule = language_path_rule(policies, &LanguageId::csharp(), &site.file, id)?;
    let actual = if site.name.is_empty() {
        "<global>"
    } else {
        &site.name
    };
    let mut item = finding(
        id,
        rule.severity,
        format!(
            "namespace {actual} should be {expected} in {}",
            project.manifest.display()
        ),
        Some(site.file.clone()),
        Some(site.line),
        None,
        None,
    );
    item.builds = builds.to_vec();
    item.related.push(RelatedLocation {
        file: project.manifest.clone(),
        line: None,
        message: format!("project {} compiles this file", project.name),
    });
    Some(item)
}
