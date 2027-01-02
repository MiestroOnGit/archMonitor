pub(super) mod files;
pub(super) mod rust_loads;

use super::support::{finding, glob_matches_any, language_path_rule};
use super::test_code::is_test_file_at;
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage, UnusedFunction};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use archmonitor_plugin_api::LanguageId;
use std::collections::HashMap;
use std::path::Path;

pub struct NoUnusedCode;

type Packages<'a> = HashMap<(&'a LanguageId, &'a Path), &'a GraphPackage>;

impl Rule for NoUnusedCode {
    fn id(&self) -> &'static str {
        "no_unused_code"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if graph.unused_functions.is_empty() {
            return Vec::new();
        }
        let packages = graph.packages.values().flat_map(|package| {
            let files = package.files.iter();
            files.map(move |file| ((&package.language, file.as_path()), package))
        });
        let packages: Packages = packages.collect();
        let mut findings = Vec::new();
        for function in &graph.unused_functions {
            let UnusedFunction { language, file, .. } = function;
            let rule = language_path_rule(policies, language, file, self.id());
            let Some(rule) = rule else {
                continue;
            };
            let is_test = || {
                function.in_test
                    || graph.test_files.contains(&(language.clone(), file.clone()))
                    || is_test_file_at(policies, language, file)
            };
            if (function.test_only || rule.params.skip_tests) && is_test() {
                continue;
            }
            let package = packages.get(&(language, file.as_path())).copied();
            let entry_points = &rule.params.entry_points;
            if is_entry_point(function, package, entry_points) {
                continue;
            }
            let usage = if function.test_only {
                "used only by tests"
            } else {
                "never used"
            };
            findings.push(finding(
                self.id(),
                rule.severity,
                format!(
                    "function {} is {usage}",
                    full_name(&function.signature, function, package)
                ),
                Some(file.clone()),
                Some(function.line),
                package.map(|package| package.name.clone()),
                None,
            ));
        }
        findings
    }
}

/// Whether a glob names the function or one that overrides it.
fn is_entry_point(
    function: &UnusedFunction,
    package: Option<&GraphPackage>,
    globs: &[String],
) -> bool {
    let names = function.names.iter();
    let names = names.map(|name| full_name(name, function, package));
    let names: Vec<String> = names.filter(|_| !globs.is_empty()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    glob_matches_any(globs, &names)
}

/// The name with its package, which some languages leave to the place of the file.
fn full_name(name: &str, function: &UnusedFunction, package: Option<&GraphPackage>) -> String {
    let package = package.filter(|_| function.needs_package);
    match package.map(|package| package.name.as_str()) {
        Some(package) if !is_inside(name, package, function.separator) => {
            format!("{package}{}{name}", function.separator)
        }
        _ => name.to_string(),
    }
}

/// Whether the name has the package already, as in a C# file with `namespace Shop { … }`.
fn is_inside(name: &str, package: &str, separator: &str) -> bool {
    let rest = name.strip_prefix(package);
    package.is_empty() || package == "." || rest.is_some_and(|rest| rest.starts_with(separator))
}
