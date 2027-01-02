use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, import_rule};
use crate::rules::test_code::InTestCode;
use crate::rules::Rule;
use archmonitor_plugin_api::{npm_package_name, slash_path, NpmManifest, PackageId};
use std::collections::HashSet;
use std::path::Path;

pub(crate) struct NoUndeclaredDependencies;

impl Rule for NoUndeclaredDependencies {
    fn id(&self) -> &'static str {
        "no_undeclared_dependencies"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if graph.npm_packages.is_empty() {
            return Vec::new();
        }
        let erased: HashSet<_> = graph
            .type_only_external
            .iter()
            .map(|(path, line, target)| (path, *line, target))
            .collect();
        let mut findings = Vec::new();
        for item in &graph.unresolved {
            if !item.external
                || item.is_in_test_code(graph, policies)
                || erased.contains(&(&item.from_file, item.line, &item.target))
            {
                continue;
            }
            let Some(id) = item.from_package.as_ref() else {
                continue;
            };
            findings.extend(undeclared(
                graph,
                policies,
                id,
                &item.from_file,
                item.line,
                &item.target,
                None,
            ));
        }
        for edge in &graph.edges {
            if edge.type_only || edge.is_in_test_code(graph, policies) {
                continue;
            }
            let Some((_, package)) = edge.to_file.as_deref().and_then(|path| owner(graph, path))
            else {
                continue;
            };
            findings.extend(undeclared(
                graph,
                policies,
                &edge.from_package,
                &edge.from_file,
                edge.line,
                &edge.raw_target,
                Some(package),
            ));
        }
        findings
    }
}

fn owner<'a>(graph: &'a ArchGraph, path: &Path) -> Option<(&'a Path, &'a NpmManifest)> {
    path.ancestors()
        .skip(1)
        .find_map(|dir| graph.npm_packages.get_key_value(dir))
        .map(|(path, manifest)| (path.as_path(), manifest))
}

fn undeclared(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    id: &PackageId,
    file: &Path,
    line: u32,
    specifier: &str,
    target: Option<&NpmManifest>,
) -> Option<Finding> {
    let name = npm_package_name(specifier)?;
    let from = graph.packages.get(id)?;
    if !matches!(from.language.as_str(), "javascript" | "typescript") {
        return None;
    }
    let rule = import_rule(policies, from, file, NoUndeclaredDependencies.id())?;
    let (dir, package) = owner(graph, file)?;
    if !package.valid || package.name.as_deref() == Some(name) || package.runtime.contains(name) {
        return None;
    }
    // A configured alias to a source file need not name the target package.
    if target.is_some_and(|other| other.name.as_deref() != Some(name)) {
        return None;
    }
    let manifest = slash_path(&dir.join("package.json"));
    let reason = if package.development.contains(name) {
        "only in devDependencies"
    } else {
        "missing"
    };
    Some(finding(
        NoUndeclaredDependencies.id(),
        rule.severity,
        format!("production import {specifier} uses {name}, {reason} in {manifest}"),
        Some(file.to_owned()),
        Some(line),
        Some(from.name.clone()),
        None,
    ))
}

pub(crate) struct NoRelativePackageImports;

impl Rule for NoRelativePackageImports {
    fn id(&self) -> &'static str {
        "no_relative_package_imports"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        graph
            .edges
            .iter()
            .filter(|edge| !edge.type_only && !edge.is_in_test_code(graph, policies))
            .filter(|edge| edge.raw_target.starts_with("./") || edge.raw_target.starts_with("../"))
            .filter_map(|edge| {
                let from = graph.packages.get(&edge.from_package)?;
                if !matches!(from.language.as_str(), "typescript" | "javascript") {
                    return None;
                }
                let rule = import_rule(policies, from, &edge.from_file, self.id())?;
                let (source_dir, source) = owner(graph, &edge.from_file)?;
                let (target_dir, target) = owner(graph, edge.to_file.as_deref()?)?;
                if source_dir == target_dir || !source.valid || !target.valid {
                    return None;
                }
                Some(finding(
                    self.id(),
                    rule.severity,
                    format!(
                        "relative import {} crosses from {} to {}",
                        edge.raw_target,
                        slash_path(&source_dir.join("package.json")),
                        slash_path(&target_dir.join("package.json"))
                    ),
                    Some(edge.from_file.clone()),
                    Some(edge.line),
                    Some(from.name.clone()),
                    graph
                        .packages
                        .get(&edge.to_package)
                        .map(|to| to.name.clone()),
                ))
            })
            .collect()
    }
}
