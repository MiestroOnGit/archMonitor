use super::harness::{case, comment_lines, file, repeated_lines, Case, Expect};

const LANG: &str = "stub";
const ROOTS: &[&str] = &["src"];

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(package_cases());
    cases.extend(skip_cases());
    cases
}

fn package_cases() -> Vec<Case> {
    vec![
        fail(
            "max_package_width",
            "three-modules",
            "  max_package_width: 2\n",
            stub_modules("src/wide", &["a", "b", "c"]),
        ),
        pass(
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            stub_modules("src/wide", &["a", "b"]),
        ),
        fail(
            "max_package_depth",
            "deep-dir",
            "  max_package_depth: 2\n",
            vec![file("src/a/b/c/leaf.stub", "stub\n")],
        ),
        pass(
            "max_package_depth",
            "shallow-dir",
            "  max_package_depth: 2\n",
            vec![file("src/a/leaf.stub", "stub\n")],
        ),
        fail(
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/app/long.stub", repeated_lines("stub", 12))],
        ),
        pass(
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/app/short.stub", "stub\n")],
        ),
        pass(
            "max_lines_per_file",
            "comment-padded-file",
            "  max_lines_per_file: 10\n",
            vec![file(
                "src/app/commented.stub",
                format!("stub\n{}", comment_lines("#", 12)),
            )],
        ),
    ]
}

fn skip_cases() -> Vec<Case> {
    let files = vec![
        file("src/app/entry.stub", "stub\n"),
        file("src/core/alpha.stub", "stub\n"),
    ];
    vec![
        skip(
            "min_interface_implementations",
            "  min_interface_implementations:\n    min: 1\n",
            files.clone(),
        ),
        skip(
            "max_injected_dependencies",
            "  max_injected_dependencies: 2\n",
            files.clone(),
        ),
        skip(
            "package_dependency_direction",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            files.clone(),
        ),
        skip(
            "no_package_cycles",
            "  no_package_cycles: true\n",
            files.clone(),
        ),
        skip(
            "max_package_fan_out",
            "  max_package_fan_out: 2\n",
            files.clone(),
        ),
        skip(
            "no_internal_imports",
            "  no_internal_imports: true\n",
            files.clone(),
        ),
        skip(
            "no_nested_types",
            "  no_nested_types: true\n",
            files.clone(),
        ),
        skip(
            "no_production_depends_on_test",
            "  no_production_depends_on_test: true\n",
            files.clone(),
        ),
        skip(
            "forbidden_dependencies",
            "  forbidden_dependencies:\n    forbidden:\n      - from: app\n        to: core\n",
            files.clone(),
        ),
        skip(
            "max_types_per_package",
            "  max_types_per_package: 1\n",
            files.clone(),
        ),
        skip(
            "max_types_per_file",
            "  max_types_per_file: 1\n",
            files.clone(),
        ),
        skip(
            "max_function_lines",
            "  max_function_lines: 1\n",
            files.clone(),
        ),
        skip(
            "max_nesting_depth",
            "  max_nesting_depth: 1\n",
            files.clone(),
        ),
        skip(
            "max_cyclomatic_complexity",
            "  max_cyclomatic_complexity: 1\n",
            files,
        ),
    ]
}

fn fail(rule: &'static str, name: &'static str, yaml: &str, files: Vec<(String, String)>) -> Case {
    case(LANG, rule, name, Expect::Finding, ROOTS, yaml, files)
}

fn pass(rule: &'static str, name: &'static str, yaml: &str, files: Vec<(String, String)>) -> Case {
    case(LANG, rule, name, Expect::Clean, ROOTS, yaml, files)
}

fn skip(rule: &'static str, yaml: &str, files: Vec<(String, String)>) -> Case {
    case(
        LANG,
        rule,
        "not-applicable",
        Expect::Clean,
        ROOTS,
        yaml,
        files,
    )
}

fn stub_modules(dir: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| file(&format!("{dir}/{name}.stub"), "stub\n"))
        .collect()
}
