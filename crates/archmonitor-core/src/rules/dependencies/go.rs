use crate::rules::{
    support::{finding, import_rule},
    test_code::is_test_file_of,
    Rule,
};
use crate::{
    graph::ArchGraph,
    policy::{PolicyIndex, ResolvedRule},
    report::Finding,
};
use archmonitor_plugin_api::GoSite;

fn check(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    id: &str,
    message: impl Fn(&archmonitor_plugin_api::GoFact, &ResolvedRule) -> Option<String>,
) -> Vec<Finding> {
    graph
        .go
        .iter()
        .filter_map(|fact| {
            let package = graph.packages.get(&fact.package)?;
            let rule = import_rule(policies, package, &fact.file, id)?;
            if is_test_file_of(&policies.for_package(package), &fact.file) {
                return None;
            }
            Some(finding(
                id,
                rule.severity,
                message(fact, &rule)?,
                Some(fact.file.clone()),
                Some(fact.line),
                Some(package.name.clone()),
                None,
            ))
        })
        .collect()
}

pub struct NoGoBlankImports;
impl Rule for NoGoBlankImports {
    fn id(&self) -> &'static str {
        "no_go_blank_imports"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        check(graph, policies, self.id(), |fact, _| {
            let site = &fact.site;
            if let GoSite::BlankImport { path, main: false } = site {
                Some(format!("blank import of {path} outside package main"))
            } else {
                None
            }
        })
    }
}

pub struct MaxGoExportedTypes;
impl Rule for MaxGoExportedTypes {
    fn id(&self) -> &'static str {
        "max_go_exported_types"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        use crate::report::RelatedLocation;
        use crate::rules::support::package_rule;
        use std::collections::BTreeMap;
        let mut exported = BTreeMap::new();
        for fact in &graph.go {
            let GoSite::NamedType { name, .. } = &fact.site else {
                continue;
            };
            if !name.starts_with(char::is_uppercase) {
                continue;
            }
            let Some(pkg) = graph.packages.get(&fact.package) else {
                continue;
            };
            if import_rule(policies, pkg, &fact.file, self.id()).is_none()
                || is_test_file_of(&policies.for_package(pkg), &fact.file)
            {
                continue;
            }
            exported
                .entry(&fact.package)
                .or_insert_with(Vec::new)
                .push(RelatedLocation {
                    file: fact.file.clone(),
                    line: Some(fact.line),
                    message: format!("exported type {name}"),
                });
        }
        exported
            .into_iter()
            .filter_map(|(id, related)| {
                let package = &graph.packages[id];
                let rule = package_rule(policies, package, self.id())?;
                let limit = rule.params.max?;
                let count = related.len() as u64;
                if count <= limit {
                    return None;
                }
                let mut hit = finding(
                    self.id(),
                    rule.severity,
                    format!("{count} exported Go types exceed the limit of {limit}"),
                    Some(related[0].file.clone()),
                    related[0].line,
                    Some(package.name.clone()),
                    None,
                )
                .measured(count, limit);
                hit.related = related;
                Some(hit)
            })
            .collect()
    }
}

pub struct GoPackageContents;
impl Rule for GoPackageContents {
    fn id(&self) -> &'static str {
        "go_package_contents"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        use archmonitor_plugin_api::TypeKind;
        check(graph, policies, self.id(), |fact, rule| {
            let site = &fact.site;
            let only = match rule.params.only.as_str() {
                "" => "no_functions",
                other => other,
            };
            let rejected = match site {
                GoSite::Function => true,
                GoSite::NamedType { kind, .. } => match only {
                    "interfaces" => *kind != Some(TypeKind::Interface),
                    "structs" => *kind != Some(TypeKind::Struct),
                    _ => false,
                },
                GoSite::Value => only != "no_functions",
                _ => false,
            };
            rejected.then(|| format!("Go declaration violates the {only} package restriction"))
        })
    }
}

pub struct NoGoPrivateResults;
impl Rule for NoGoPrivateResults {
    fn id(&self) -> &'static str {
        "no_go_private_results"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let declared: std::collections::HashSet<_> = graph
            .go
            .iter()
            .filter_map(|fact| {
                let GoSite::NamedType { name, .. } = &fact.site else {
                    return None;
                };
                let pkg = graph.packages.get(&fact.package)?;
                (!is_test_file_of(&policies.for_package(pkg), &fact.file))
                    .then_some((&fact.package, name))
            })
            .collect();
        check(graph, policies, self.id(), |fact, _| {
            let GoSite::Return { function, name } = &fact.site else {
                return None;
            };
            declared
                .contains(&(&fact.package, name))
                .then(|| format!("exported function {function} returns unexported type {name}"))
        })
    }
}

pub struct GoInterfaceOwnership;
impl Rule for GoInterfaceOwnership {
    fn id(&self) -> &'static str {
        "go_interface_ownership"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        use crate::{rules::support::subject_matches_glob, scope::PackageNames};
        check(graph, policies, self.id(), |fact, rule| {
            let GoSite::Interface { owner, name } = &fact.site else {
                return None;
            };
            let target = graph.packages.get(owner)?;
            let ports = &rule.params.ports;
            let names = PackageNames::new(&ports.directory, target);
            if ports
                .value
                .iter()
                .any(|pattern| subject_matches_glob(pattern, &names))
            {
                return None;
            }
            Some(format!(
                "interface {name} belongs to {} instead of the consumer or a ports package",
                target.name
            ))
        })
    }
}
