const RULE_SUMMARIES: &[(&str, &str)] = &[
    (
        "no_duplicate_rust_loads",
        "Find Rust source files loaded more than once in a crate",
    ),
    (
        "no_unreachable_files",
        "Find production files that no configured entry file reaches",
    ),
    (
        "no_private_python_imports",
        "Keep private Python modules and names inside their package",
    ),
    (
        "no_relative_package_imports",
        "Use a package name for imports between npm packages",
    ),
    (
        "no_undeclared_dependencies",
        "runtime imports must be declared in the nearest package.json",
    ),
    (
        "min_interface_implementations",
        "each contract must have at least N concrete implementations",
    ),
    (
        "max_package_width",
        "a package may have at most N immediate children",
    ),
    (
        "max_package_depth",
        "a package may be nested at most N levels deep",
    ),
    (
        "max_injected_dependencies",
        "an injection site may take at most N collaborators",
    ),
    (
        "package_dependency_direction",
        "named layers may depend only in the configured direction",
    ),
    (
        "no_package_cycles",
        "packages may not form dependency cycles",
    ),
    (
        "max_package_fan_out",
        "a package may depend on at most N other packages",
    ),
    (
        "no_internal_imports",
        "other packages may use only a package's public entry points",
    ),
    (
        "no_nested_types",
        "types may not be declared inside another type or function",
    ),
    (
        "no_production_depends_on_test",
        "production packages may not depend on test packages",
    ),
    (
        "weakened_tests",
        "a change may not make a test check less than before",
    ),
    (
        "missed_edits",
        "a change should not leave out a file that nearly always changes with another one",
    ),
    (
        "forbidden_dependencies",
        "configured packages may not depend on other packages or libraries",
    ),
    (
        "no_duplicate_code",
        "a block of code may not appear more than once in the same language",
    ),
    (
        "no_unused_code",
        "a function or method may not be without a use in the project",
    ),
    (
        "max_types_per_package",
        "a package may contain at most N types",
    ),
    (
        "max_types_per_file",
        "a source file may declare at most N top-level types",
    ),
    (
        "max_lines_per_file",
        "a source file may have at most N lines",
    ),
    (
        "max_function_lines",
        "a function or method may have at most N lines",
    ),
    (
        "max_nesting_depth",
        "control-flow nesting inside a function may be at most N",
    ),
    (
        "max_cyclomatic_complexity",
        "a function or method may have at most N cyclomatic complexity",
    ),
];

/// One-line description of a built-in rule.
pub fn rule_summary(rule_id: &str) -> &'static str {
    RULE_SUMMARIES
        .iter()
        .find(|(id, _)| *id == rule_id)
        .map(|(_, summary)| *summary)
        .unwrap_or("built-in architecture rule")
}
