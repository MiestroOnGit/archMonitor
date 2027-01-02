use crate::config::Severity;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

mod dependencies;
mod forbidden_dependencies;
mod layers;
mod limits;
mod max_injected_dependencies;
mod max_package_depth;
mod max_package_fan_out;
mod max_package_width;
mod max_types_per_package;
mod min_interface_implementations;
mod missed_edits;
mod no_duplicate_code;
mod no_internal_imports;
pub(crate) use no_internal_imports::rust::coverage as item_coverage;
mod no_nested_types;
use dependencies::no_package_cycles;
mod no_unused_code;
mod package_dependency_direction;
mod support;
mod test_code;
pub(crate) use test_code::unpaired_calls;
mod texts;

pub(crate) use forbidden_dependencies::open_paths;
pub(crate) use layers::package_is_in_layer;
pub(crate) use no_unused_code::files::check_entry_files;
pub(crate) use support::{path_excluded, subject_matches_glob as package_matches_glob};
pub(crate) use test_code::{is_test_file_of, test_files};
pub(crate) use texts::add_remedies;
pub use texts::rule_summary;

/// Rule strategy. Core iterates rules and never switches on rule id in the pipeline.
/// Rules may read the merged graph, resolved policy, and source locations.
/// Rules may not read YAML, CLI flags, or a language AST.
pub trait Rule: Send + Sync {
    fn id(&self) -> &'static str;
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding>;
}

pub struct RuleEngine {
    rules: Vec<Box<dyn Rule>>,
}

impl RuleEngine {
    pub fn new(rules: Vec<Box<dyn Rule>>) -> Self {
        Self { rules }
    }

    pub fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for rule in &self.rules {
            if crate::config::IMPORT_RULES.contains(&rule.id())
                || matches!(
                    rule.id(),
                    "no_type_cycles"
                        | "no_base_uses_derived"
                        | "no_duplicate_rust_loads"
                        | "go_interface_ownership"
                        | "no_go_blank_imports"
                        | "max_go_exported_types"
                        | "go_package_contents"
                        | "no_go_private_results"
                )
            {
                findings.extend(graph.by_build(|view| rule.evaluate(view, policies)));
            } else {
                findings.extend(rule.evaluate(graph, policies));
            }
        }
        findings
            .into_iter()
            .filter(|finding| finding.severity != Severity::Off)
            .collect()
    }
}

/// Built-in rules. The rules agent fills this list.
pub fn builtin_rules() -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(min_interface_implementations::MinInterfaceImplementations),
        Box::new(max_package_width::MaxPackageWidth),
        Box::new(max_package_depth::MaxPackageDepth),
        Box::new(max_injected_dependencies::MaxInjectedDependencies),
        Box::new(package_dependency_direction::PackageDependencyDirection),
        Box::new(dependencies::no_file_cycles::NoFileCycles),
        Box::new(dependencies::max_package_fan_in::MaxPackageFanIn),
        Box::new(dependencies::no_unresolved_project_imports::NoUnresolvedProjectImports),
        Box::new(dependencies::independent_packages::IndependentPackages),
        Box::new(dependencies::no_private_header_leaks::NoPrivateHeaderLeaks),
        Box::new(dependencies::go::NoGoBlankImports),
        Box::new(dependencies::go::MaxGoExportedTypes),
        Box::new(dependencies::go::GoPackageContents),
        Box::new(dependencies::go::NoGoPrivateResults),
        Box::new(dependencies::no_base_uses_derived::NoBaseUsesDerived),
        Box::new(dependencies::no_type_cycles::NoTypeCycles),
        Box::new(dependencies::go::GoInterfaceOwnership),
        Box::new(no_package_cycles::NoPackageCycles),
        Box::new(layers::namespace_matches_folders::NamespaceMatchesFolders),
        Box::new(max_package_fan_out::MaxPackageFanOut),
        Box::new(no_internal_imports::NoInternalImports),
        Box::new(no_nested_types::NoNestedTypes),
        Box::new(test_code::NoProductionDependsOnTest),
        Box::new(no_internal_imports::NoUndeclaredDependencies),
        Box::new(no_internal_imports::NoRelativePackageImports),
        Box::new(no_internal_imports::NoPrivatePythonImports),
        Box::new(no_unused_code::rust_loads::NoDuplicateRustLoads),
        Box::new(no_unused_code::files::NoUnreachableFiles),
        Box::new(test_code::WeakenedTests),
        Box::new(missed_edits::MissedEdits),
        Box::new(forbidden_dependencies::protected::ProtectedDependencies),
        Box::new(forbidden_dependencies::ForbiddenDependencies),
        Box::new(no_duplicate_code::NoDuplicateCode),
        Box::new(no_unused_code::NoUnusedCode),
        Box::new(max_types_per_package::MaxTypesPerPackage),
        Box::new(limits::MaxTypesPerFile),
        Box::new(limits::MaxLinesPerFile),
        Box::new(limits::MaxFunctionLines),
        Box::new(limits::MaxNestingDepth),
        Box::new(limits::MaxCyclomaticComplexity),
    ]
}
