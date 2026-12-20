use super::harness::{case, file, Case, Expect};

#[path = "java_limits.rs"]
mod limits;

const LANG: &str = "java";
const ROOTS: &[&str] = &["src"];

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(contract_cases());
    cases.extend(package_cases());
    cases.extend(dependency_cases());
    cases.extend(type_cases());
    cases.extend(limits::limit_cases());
    cases
}

fn contract_cases() -> Vec<Case> {
    vec![
        fail(
            "min_interface_implementations",
            "unimplemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![file(
                "src/api/Port.java",
                "package api;\npublic interface Port {}\n",
            )],
        ),
        pass(
            "min_interface_implementations",
            "implemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![
                file("src/api/Port.java", "package api;\npublic interface Port {}\n"),
                file(
                    "src/api/Impl.java",
                    "package api;\npublic class Impl implements Port {}\n",
                ),
            ],
        ),
        fail(
            "max_injected_dependencies",
            "wide-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/app/Service.java",
                "package app;\npublic class Service { public Service(DepA a, DepB b, DepC c) {} }\nclass DepA {}\nclass DepB {}\nclass DepC {}\n",
            )],
        ),
        pass(
            "max_injected_dependencies",
            "narrow-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/app/Service.java",
                "package app;\npublic class Service { public Service(DepA a, DepB b) {} }\nclass DepA {}\nclass DepB {}\n",
            )],
        ),
    ]
}

fn package_cases() -> Vec<Case> {
    vec![
        fail(
            "max_package_width",
            "three-modules",
            "  max_package_width: 2\n",
            java_files("wide", &["A", "B", "C"]),
        ),
        pass(
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            java_files("wide", &["A", "B"]),
        ),
        fail(
            "max_package_depth",
            "deep-package",
            "  max_package_depth: 2\n",
            vec![file(
                "src/a/b/c/d/Leaf.java",
                "package a.b.c.d;\npublic class Leaf {}\n",
            )],
        ),
        pass(
            "max_package_depth",
            "shallow-package",
            "  max_package_depth: 2\n",
            vec![file(
                "src/a/b/Leaf.java",
                "package a.b;\npublic class Leaf {}\n",
            )],
        ),
    ]
}

fn dependency_cases() -> Vec<Case> {
    let mut cases = graph_dependency_cases();
    cases.extend(boundary_dependency_cases());
    cases
}

fn graph_dependency_cases() -> Vec<Case> {
    vec![
        fail(
            "package_dependency_direction",
            "upward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file("src/api/Api.java", "package api;\npublic class Api {}\n"),
                file(
                    "src/domain/Domain.java",
                    "package domain;\nimport api.Api;\npublic class Domain {}\n",
                ),
            ],
        ),
        pass(
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file(
                    "src/api/Api.java",
                    "package api;\nimport domain.Domain;\npublic class Api {}\n",
                ),
                file(
                    "src/domain/Domain.java",
                    "package domain;\npublic class Domain {}\n",
                ),
            ],
        ),
        fail(
            "no_package_cycles",
            "two-cycle",
            "  no_package_cycles: true\n",
            cycle_files(true),
        ),
        pass(
            "no_package_cycles",
            "one-way",
            "  no_package_cycles: true\n",
            cycle_files(false),
        ),
        fail(
            "max_package_fan_out",
            "three-targets",
            "  max_package_fan_out: 2\n",
            fan_files(3),
        ),
        pass(
            "max_package_fan_out",
            "two-targets",
            "  max_package_fan_out: 2\n",
            fan_files(2),
        ),
    ]
}

fn boundary_dependency_cases() -> Vec<Case> {
    vec![
        fail(
            "no_internal_imports",
            "nested-type",
            "  no_internal_imports: true\n",
            vec![
                file(
                    "src/api/Port.java",
                    "package api;\npublic class Port {}\n",
                ),
                file(
                    "src/api/nested/Helper.java",
                    "package api;\npublic class Helper {}\n",
                ),
                file(
                    "src/app/App.java",
                    "package app;\nimport api.Helper;\npublic class App {}\n",
                ),
            ],
        ),
        pass(
            "no_internal_imports",
            "package-root",
            "  no_internal_imports: true\n",
            vec![
                file(
                    "src/api/Port.java",
                    "package api;\npublic class Port {}\n",
                ),
                file(
                    "src/app/App.java",
                    "package app;\nimport api.Port;\npublic class App {}\n",
                ),
            ],
        ),
        fail(
            "no_production_depends_on_test",
            "main-imports-test",
            "  no_production_depends_on_test: true\n",
            prod_test_files(true),
        ),
        pass(
            "no_production_depends_on_test",
            "main-only",
            "  no_production_depends_on_test: true\n",
            prod_test_files(false),
        ),
        fail(
            "forbidden_dependencies",
            "domain-to-infra",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(true),
        ),
        pass(
            "forbidden_dependencies",
            "domain-only",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(false),
        ),
    ]
}

fn type_cases() -> Vec<Case> {
    vec![
        fail(
            "no_nested_types",
            "member-class",
            "  no_nested_types: true\n",
            vec![file(
                "src/app/Outer.java",
                "package app;\npublic class Outer { class Inner {} }\n",
            )],
        ),
        pass(
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            vec![file(
                "src/app/Outer.java",
                "package app;\npublic class Outer {}\nclass Sibling {}\n",
            )],
        ),
        fail(
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/app/Types.java",
                "package app;\nclass A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/app/Types.java",
                "package app;\nclass A {}\nclass B {}\n",
            )],
        ),
        fail(
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/app/Types.java",
                "package app;\nclass A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/app/Types.java",
                "package app;\nclass A {}\nclass B {}\n",
            )],
        ),
    ]
}

pub(super) fn fail(
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(LANG, rule, name, Expect::Finding, ROOTS, yaml, files)
}

pub(super) fn pass(
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(LANG, rule, name, Expect::Clean, ROOTS, yaml, files)
}

fn java_files(package: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| {
            file(
                &format!("src/{package}/{name}.java"),
                format!("package {package};\npublic class {name} {{}}\n"),
            )
        })
        .collect()
}

fn cycle_files(cycle: bool) -> Vec<(String, String)> {
    let back = if cycle { "import a.TypeA;\n" } else { "" };
    vec![
        file(
            "src/a/TypeA.java",
            "package a;\nimport b.TypeB;\npublic class TypeA {}\n",
        ),
        file(
            "src/b/TypeB.java",
            format!("package b;\n{back}public class TypeB {{}}\n"),
        ),
    ]
}

fn fan_files(count: usize) -> Vec<(String, String)> {
    let imports: String = (0..count)
        .map(|index| format!("import p{index}.T{index};\n"))
        .collect();
    let mut files = vec![file(
        "src/app/App.java",
        format!("package app;\n{imports}public class App {{}}\n"),
    )];
    for index in 0..count {
        files.push(file(
            &format!("src/p{index}/T{index}.java"),
            format!("package p{index};\npublic class T{index} {{}}\n"),
        ));
    }
    files
}

fn prod_test_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "import fixtures.Helper;\n"
    } else {
        ""
    };
    vec![
        file(
            "src/main/java/app/App.java",
            format!("package app;\n{import}public class App {{}}\n"),
        ),
        file(
            "src/test/java/fixtures/Helper.java",
            "package fixtures;\npublic class Helper {}\n",
        ),
        file(
            "src/main/java/app/Peer.java",
            "package app;\npublic class Peer {}\n",
        ),
    ]
}

fn forbidden_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "import infrastructure.Store;\n"
    } else {
        ""
    };
    vec![
        file(
            "src/domain/Domain.java",
            format!("package domain;\n{import}public class Domain {{}}\n"),
        ),
        file(
            "src/infrastructure/Store.java",
            "package infrastructure;\npublic class Store {}\n",
        ),
    ]
}
