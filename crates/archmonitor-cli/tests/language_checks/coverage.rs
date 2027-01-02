use super::c_family::{c_cases, cpp_cases};
use super::csharp;
use super::ecma::{javascript_cases, typescript_cases};
use super::examples;
use super::harness::{Case, Expect};
use super::java;
use super::python;
use super::rust;
use super::stub;
use std::collections::BTreeSet;

pub fn all_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(java::cases());
    cases.extend(csharp::cases());
    cases.extend(typescript_cases());
    cases.extend(javascript_cases());
    cases.extend(python::cases());
    cases.extend(c_cases());
    cases.extend(cpp_cases());
    cases.extend(rust::cases());
    cases.extend(examples::cases("go"));
    cases.extend(examples::cases("kotlin"));
    cases.extend(stub::cases());
    let own_cases = languages()
        .iter()
        .filter(|it| !["go", "kotlin"].contains(it));
    let rules = [
        "go_interface_ownership",
        "no_go_private_results",
        "go_package_contents",
        "max_go_exported_types",
        "no_go_blank_imports",
        "no_private_header_leaks",
        "independent_packages",
        "no_unresolved_project_imports",
        "max_package_fan_in",
        "no_file_cycles",
        "protected_dependencies",
        "no_base_uses_derived",
        "no_type_cycles",
        "no_duplicate_code",
        "no_unused_code",
        "no_undeclared_dependencies",
        "no_relative_package_imports",
        "no_private_python_imports",
        "no_duplicate_rust_loads",
        "no_unreachable_files",
        "namespace_matches_folders",
        "no_duplicate_code",
        "no_unused_code",
    ];
    cases.extend(own_cases.flat_map(|language| {
        let cases = rules.map(|rule| examples::cases_of(language, rule));
        cases.into_iter().flatten()
    }));
    cases
}

pub fn languages() -> &'static [&'static str] {
    &[
        "java",
        "csharp",
        "typescript",
        "javascript",
        "python",
        "c",
        "cpp",
        "rust",
        "go",
        "kotlin",
        "stub",
    ]
}

pub fn assert_matrix(cases: &[Case]) {
    for language in languages() {
        assert_language_matrix(language, cases);
    }
}

fn assert_language_matrix(language: &str, cases: &[Case]) {
    for rule in examples::rules() {
        let matching: Vec<_> = cases
            .iter()
            .filter(|case| case.language == language && case.rule == rule)
            .collect();
        assert!(
            !matching.is_empty(),
            "{language} is missing coverage for {rule}"
        );
        if skipped_rule(language, rule) {
            assert!(
                matching.iter().all(|case| case.expect == Expect::Clean),
                "{language} {rule} should stay not applicable"
            );
            continue;
        }
        assert!(
            matching.iter().any(|case| case.expect == Expect::Finding),
            "{language} {rule} needs a failing case"
        );
        assert!(
            matching.iter().any(|case| case.expect == Expect::Clean),
            "{language} {rule} needs a passing case"
        );
    }
    let rules: BTreeSet<_> = cases
        .iter()
        .filter(|case| case.language == language)
        .map(|case| case.rule)
        .collect();
    assert_eq!(
        rules.len(),
        examples::rules().count(),
        "{language} covered {rules:?}"
    );
}

fn skipped_rule(language: &str, rule: &str) -> bool {
    match (language, rule) {
        (lang, "go_interface_ownership") => !matches!(lang, "go"),
        (lang, "no_go_private_results") => !matches!(lang, "go"),
        (lang, "go_package_contents") => !matches!(lang, "go"),
        (lang, "max_go_exported_types") => !matches!(lang, "go"),
        (lang, "no_go_blank_imports") => !matches!(lang, "go"),
        (lang, "no_private_header_leaks") => !matches!(lang, "c" | "cpp"),
        (lang, "no_base_uses_derived") => !matches!(lang, "csharp"),
        (lang, "no_type_cycles") => !matches!(lang, "java" | "kotlin" | "csharp"),
        (lang, "no_file_cycles") => {
            !matches!(lang, "c" | "cpp" | "python" | "typescript" | "javascript")
        }
        (_, "no_unreachable_files") => !matches!(
            language,
            "javascript" | "typescript" | "c" | "cpp" | "rust" | "python"
        ),
        (_, "no_duplicate_rust_loads") => language != "rust",
        (_, "no_private_python_imports") => language != "python",
        (_, "no_undeclared_dependencies" | "no_relative_package_imports") => {
            !matches!(language, "typescript" | "javascript")
        }
        (lang, "namespace_matches_folders") => !matches!(lang, "csharp"),
        ("javascript" | "c", "min_interface_implementations") => true,
        ("c", "max_injected_dependencies") => true,
        ("stub", rule) => !matches!(
            rule,
            "max_package_width" | "max_package_depth" | "max_lines_per_file"
        ),
        _ => false,
    }
}
