use super::harness::{case, file, Case, Expect};

#[path = "csharp_limits.rs"]
mod limits;

const LANG: &str = "csharp";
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
                "src/Api/Port.cs",
                "namespace Api;\npublic interface Port {}\n",
            )],
        ),
        pass(
            "min_interface_implementations",
            "implemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![
                file("src/Api/Port.cs", "namespace Api;\npublic interface Port {}\n"),
                file(
                    "src/Api/Impl.cs",
                    "namespace Api;\npublic class Impl : Port {}\n",
                ),
            ],
        ),
        fail(
            "max_injected_dependencies",
            "wide-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/App/Service.cs",
                "namespace App;\npublic class Service { public Service(DepA a, DepB b, DepC c) {} }\nclass DepA {}\nclass DepB {}\nclass DepC {}\n",
            )],
        ),
        pass(
            "max_injected_dependencies",
            "narrow-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/App/Service.cs",
                "namespace App;\npublic class Service { public Service(DepA a, DepB b) {} }\nclass DepA {}\nclass DepB {}\n",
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
            cs_files("Wide", &["A", "B", "C"]),
        ),
        pass(
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            cs_files("Wide", &["A", "B"]),
        ),
        fail(
            "max_package_depth",
            "deep-namespace",
            "  max_package_depth: 2\n",
            vec![file(
                "src/A/B/C/D/Leaf.cs",
                "namespace A.B.C.D;\npublic class Leaf {}\n",
            )],
        ),
        pass(
            "max_package_depth",
            "shallow-namespace",
            "  max_package_depth: 2\n",
            vec![file(
                "src/A/B/Leaf.cs",
                "namespace A.B;\npublic class Leaf {}\n",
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
            "  package_dependency_direction:\n    layers: [Api, Domain]\n",
            vec![
                file(
                    "src/Api/ApiType.cs",
                    "namespace Api;\npublic class ApiType {}\n",
                ),
                file(
                    "src/Domain/DomainType.cs",
                    "using Api;\nnamespace Domain;\npublic class DomainType {}\n",
                ),
            ],
        ),
        pass(
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [Api, Domain]\n",
            vec![
                file(
                    "src/Api/ApiType.cs",
                    "using Domain;\nnamespace Api;\npublic class ApiType {}\n",
                ),
                file(
                    "src/Domain/DomainType.cs",
                    "namespace Domain;\npublic class DomainType {}\n",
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
                file("src/Api/Port.cs", "namespace Api;\npublic class Port {}\n"),
                file(
                    "src/Api/Nested/Helper.cs",
                    "namespace Api;\npublic class Helper {}\n",
                ),
                file(
                    "src/App/App.cs",
                    "using Api.Helper;\nnamespace App;\npublic class App {}\n",
                ),
            ],
        ),
        pass(
            "no_internal_imports",
            "package-root",
            "  no_internal_imports: true\n",
            vec![
                file("src/Api/Port.cs", "namespace Api;\npublic class Port {}\n"),
                file(
                    "src/App/App.cs",
                    "using Api;\nnamespace App;\npublic class App {}\n",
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
            "  forbidden_dependencies:\n    forbidden:\n      - from: Domain\n        to: Infrastructure\n",
            forbidden_files(true),
        ),
        pass(
            "forbidden_dependencies",
            "domain-only",
            "  forbidden_dependencies:\n    forbidden:\n      - from: Domain\n        to: Infrastructure\n",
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
                "src/App/Outer.cs",
                "namespace App;\npublic class Outer { class Inner {} }\n",
            )],
        ),
        pass(
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            vec![file(
                "src/App/Outer.cs",
                "namespace App;\npublic class Outer {}\nclass Sibling {}\n",
            )],
        ),
        fail(
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/App/Types.cs",
                "namespace App;\nclass A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/App/Types.cs",
                "namespace App;\nclass A {}\nclass B {}\n",
            )],
        ),
        fail(
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/App/Types.cs",
                "namespace App;\nclass A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/App/Types.cs",
                "namespace App;\nclass A {}\nclass B {}\n",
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

fn cs_files(namespace: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| {
            file(
                &format!("src/{namespace}/{name}.cs"),
                format!("namespace {namespace};\npublic class {name} {{}}\n"),
            )
        })
        .collect()
}

fn cycle_files(cycle: bool) -> Vec<(String, String)> {
    let back = if cycle { "using A;\n" } else { "" };
    vec![
        file(
            "src/A/TypeA.cs",
            "using B;\nnamespace A;\npublic class TypeA {}\n",
        ),
        file(
            "src/B/TypeB.cs",
            format!("{back}namespace B;\npublic class TypeB {{}}\n"),
        ),
    ]
}

fn fan_files(count: usize) -> Vec<(String, String)> {
    let usings: String = (0..count)
        .map(|index| format!("using P{index};\n"))
        .collect();
    let mut files = vec![file(
        "src/App/App.cs",
        format!("{usings}namespace App;\npublic class App {{}}\n"),
    )];
    for index in 0..count {
        files.push(file(
            &format!("src/P{index}/T{index}.cs"),
            format!("namespace P{index};\npublic class T{index} {{}}\n"),
        ));
    }
    files
}

fn prod_test_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "using Fixtures.Helper;\n"
    } else {
        ""
    };
    vec![
        file(
            "src/main/App.cs",
            format!("{import}namespace App;\npublic class App {{}}\n"),
        ),
        file(
            "src/test/Helper.cs",
            "namespace Fixtures;\npublic class Helper {}\n",
        ),
        file("src/main/Peer.cs", "namespace App;\npublic class Peer {}\n"),
    ]
}

fn forbidden_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "using Infrastructure;\n"
    } else {
        ""
    };
    vec![
        file(
            "src/Domain/DomainType.cs",
            format!("{import}namespace Domain;\npublic class DomainType {{}}\n"),
        ),
        file(
            "src/Infrastructure/Store.cs",
            "namespace Infrastructure;\npublic class Store {}\n",
        ),
    ]
}
