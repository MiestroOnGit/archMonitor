use super::indirect::indirect;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, RuleParams};
use crate::report::Finding;
use crate::rules::{
    support::{finding, import_rule, subject_matches_glob},
    test_code::InTestCode,
    Rule,
};
use crate::scope::PackageNames;

pub struct IndependentPackages;
impl Rule for IndependentPackages {
    fn id(&self) -> &'static str {
        "independent_packages"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if !policies.config().turns_on(self.id()) {
            return vec![];
        }
        let mut found = indirect(graph, policies, self.id(), allowed);
        for edge in &graph.edges {
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(to) = graph.packages.get(&edge.to_package) else {
                continue;
            };
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            if edge.is_rust_mod_declaration(from)
                || (rule.params.skip_tests && edge.is_in_test_code(graph, policies))
                || allowed(from, to, &rule.params)
            {
                continue;
            }
            let msg = format!(
                "package {} imports independent sibling {}",
                from.name, to.name
            );
            found.push(finding(
                self.id(),
                rule.severity,
                msg,
                Some(edge.from_file.clone()),
                Some(edge.line),
                Some(from.name.clone()),
                None,
            ));
        }
        found
    }
}

fn allowed(from: &GraphPackage, to: &GraphPackage, params: &RuleParams) -> bool {
    let shared = |p| {
        let names = PackageNames::new(&params.shared.directory, p);
        params
            .shared
            .value
            .iter()
            .any(|s| subject_matches_glob(s, &names))
    };
    if shared(from) || shared(to) {
        return true;
    }
    let a = PackageNames::new(&params.parents.directory, from);
    let b = PackageNames::new(&params.parents.directory, to);
    let separator = match from.language.as_str() {
        "java" | "kotlin" | "csharp" => ".",
        "rust" => "::",
        _ => "/",
    };
    !params.parents.value.iter().any(|parent| {
        siblings(&a.name, &b.name, parent, separator) || siblings(&a.path, &b.path, parent, "/")
    })
}

fn siblings(a: &str, b: &str, parent: &str, separator: &str) -> bool {
    let first = |name: &str| {
        if name == parent || name.is_empty() {
            return None;
        }
        let path = if parent == "." {
            name
        } else {
            name.strip_prefix(parent)?.strip_prefix(separator)?
        };
        path.split(separator).next().map(str::to_owned)
    };
    matches!((first(a),first(b)),(Some(left),Some(right)) if left!=right)
}
