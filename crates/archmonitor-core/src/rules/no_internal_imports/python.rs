use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, import_rule};
use crate::rules::test_code::InTestCode;
use crate::rules::Rule;
use archmonitor_plugin_api::slash_path;
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct NoPrivatePythonImports;

impl Rule for NoPrivatePythonImports {
    fn id(&self) -> &'static str {
        "no_private_python_imports"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let hidden: HashMap<_, _> = graph
            .private_python_imports
            .iter()
            .map(|item| ((&item.from_file, item.line, item.to_file.as_path()), item))
            .collect();
        graph
            .edges
            .iter()
            .filter(|edge| !edge.is_in_test_code(graph, policies))
            .filter_map(|edge| {
                let from = graph.packages.get(&edge.from_package)?;
                if from.language.as_str() != "python" {
                    return None;
                }
                let target = edge.to_file.as_deref()?;
                let rule = import_rule(policies, from, &edge.from_file, self.id())?;
                let message = if let Some(module) = private_module(&edge.from_file, target) {
                    format!(
                        "{} is private to {}",
                        slash_path(module),
                        slash_path(module.parent()?)
                    )
                } else {
                    let item = hidden.get(&(&edge.from_file, edge.line, target))?;
                    format!(
                        "{} is missing from the public names in {}",
                        item.name,
                        slash_path(&item.declaration)
                    )
                };
                Some(finding(
                    self.id(),
                    rule.severity,
                    message,
                    Some(edge.from_file.clone()),
                    Some(edge.line),
                    Some(from.name.clone()),
                    Some(graph.packages.get(&edge.to_package)?.name.clone()),
                ))
            })
            .collect()
    }
}

fn private_module<'a>(from: &Path, target: &'a Path) -> Option<&'a Path> {
    target.ancestors().find(|path| {
        let Some(parent) = path.parent() else {
            return false;
        };
        let name = if *path == target {
            path.file_stem()
        } else {
            path.file_name()
        };
        name.and_then(|name| name.to_str()).is_some_and(|name| {
            name.starts_with('_') && !(name.starts_with("__") && name.ends_with("__"))
        }) && !from.starts_with(parent)
    })
}
