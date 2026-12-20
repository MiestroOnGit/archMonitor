use super::harness::{
    case, comment_lines, cyclo_indent_ifs, file, indent_function, nested_indent_ifs,
    repeated_lines, Case, Expect,
};

const LANG: &str = "python";
const ROOTS: &[&str] = &["src"];

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(contract_cases());
    cases.extend(package_cases());
    cases.extend(dependency_cases());
    cases.extend(type_cases());
    cases.extend(limit_cases());
    cases
}

fn contract_cases() -> Vec<Case> {
    vec![
        fail(
            "min_interface_implementations",
            "unimplemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![file(
                "src/api/ports.py",
                "from abc import ABC\nclass Port(ABC):\n    pass\n",
            )],
        ),
        pass(
            "min_interface_implementations",
            "implemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![
                file(
                    "src/api/ports.py",
                    "from abc import ABC\nclass Port(ABC):\n    pass\n",
                ),
                file(
                    "src/api/impl.py",
                    "from api.ports import Port\nclass Impl(Port):\n    def run(self):\n        pass\n",
                ),
            ],
        ),
        fail(
            "max_injected_dependencies",
            "wide-init",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/app/service.py",
                "class Service:\n    def __init__(self, a, b, c):\n        self.a = a\n",
            )],
        ),
        pass(
            "max_injected_dependencies",
            "narrow-init",
            "  max_injected_dependencies: 2\n",
            vec![file(
                "src/app/service.py",
                "class Service:\n    def __init__(self, a, b):\n        self.a = a\n",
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
            py_modules("src/wide", &["a", "b", "c"]),
        ),
        pass(
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            py_modules("src/wide", &["a", "b"]),
        ),
        fail(
            "max_package_depth",
            "deep-dir",
            "  max_package_depth: 2\n",
            vec![file("src/a/b/c/leaf.py", "VALUE = 1\n")],
        ),
        pass(
            "max_package_depth",
            "shallow-dir",
            "  max_package_depth: 2\n",
            vec![file("src/a/leaf.py", "VALUE = 1\n")],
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
                file("src/api/api.py", "VALUE = 1\n"),
                file("src/domain/domain.py", "from api.api import VALUE\n"),
            ],
        ),
        pass(
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file("src/api/api.py", "from domain.domain import VALUE\n"),
                file("src/domain/domain.py", "VALUE = 1\n"),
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
            "non-entry",
            "  no_internal_imports: true\n",
            internal_files(true),
        ),
        pass(
            "no_internal_imports",
            "init-entry",
            "  no_internal_imports: true\n",
            internal_files(false),
        ),
        fail(
            "no_production_depends_on_test",
            "src-imports-tests",
            "  no_production_depends_on_test: true\n",
            prod_test_files(true),
        ),
        pass(
            "no_production_depends_on_test",
            "src-only",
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
            "nested-class",
            "  no_nested_types: true\n",
            vec![file(
                "src/app/outer.py",
                "class Outer:\n    class Inner:\n        pass\n",
            )],
        ),
        pass(
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            vec![file("src/app/outer.py", "class Outer:\n    pass\n")],
        ),
        fail(
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/app/types.py",
                "class A:\n    pass\nclass B:\n    pass\nclass C:\n    pass\n",
            )],
        ),
        pass(
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            vec![file(
                "src/app/types.py",
                "class A:\n    pass\nclass B:\n    pass\n",
            )],
        ),
        fail(
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/app/types.py",
                "class A:\n    pass\nclass B:\n    pass\nclass C:\n    pass\n",
            )],
        ),
        pass(
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            vec![file(
                "src/app/types.py",
                "class A:\n    pass\nclass B:\n    pass\n",
            )],
        ),
    ]
}

fn limit_cases() -> Vec<Case> {
    vec![
        fail(
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/app/long.py", repeated_lines("VALUE = 1", 12))],
        ),
        pass(
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/app/short.py", "VALUE = 1\n")],
        ),
        pass(
            "max_lines_per_file",
            "comment-padded-file",
            "  max_lines_per_file: 10\n",
            vec![file(
                "src/app/commented.py",
                format!("VALUE = 1\n{}", comment_lines("#", 12)),
            )],
        ),
        fail(
            "max_function_lines",
            "long-function",
            "  max_function_lines: 5\n",
            vec![file(
                "src/app/work.py",
                indent_function("def work():", "    n = 1", 8),
            )],
        ),
        pass(
            "max_function_lines",
            "short-function",
            "  max_function_lines: 5\n",
            vec![file("src/app/work.py", "def work():\n    return 1\n")],
        ),
        fail(
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/app/work.py",
                nested_indent_ifs("def work(n):", 3),
            )],
        ),
        pass(
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/app/work.py",
                nested_indent_ifs("def work(n):", 1),
            )],
        ),
        fail(
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            vec![file("src/app/work.py", cyclo_indent_ifs("def work(n):", 4))],
        ),
        pass(
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            vec![file("src/app/work.py", cyclo_indent_ifs("def work(n):", 1))],
        ),
    ]
}

fn fail(rule: &'static str, name: &'static str, yaml: &str, files: Vec<(String, String)>) -> Case {
    case(LANG, rule, name, Expect::Finding, ROOTS, yaml, files)
}

fn pass(rule: &'static str, name: &'static str, yaml: &str, files: Vec<(String, String)>) -> Case {
    case(LANG, rule, name, Expect::Clean, ROOTS, yaml, files)
}

fn py_modules(dir: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| file(&format!("{dir}/{name}.py"), "VALUE = 1\n"))
        .collect()
}

fn cycle_files(cycle: bool) -> Vec<(String, String)> {
    let back = if cycle {
        "from a.mod import VALUE\n"
    } else {
        ""
    };
    vec![
        file("src/a/mod.py", "from b.mod import VALUE\nVALUE = 1\n"),
        file("src/b/mod.py", format!("{back}VALUE = 1\n")),
    ]
}

fn fan_files(count: usize) -> Vec<(String, String)> {
    let imports: String = (0..count)
        .map(|index| format!("from p{index}.mod import VALUE\n"))
        .collect();
    let mut files = vec![file("src/app/mod.py", imports)];
    for index in 0..count {
        files.push(file(&format!("src/p{index}/mod.py"), "VALUE = 1\n"));
    }
    files
}

fn internal_files(internal: bool) -> Vec<(String, String)> {
    let import = if internal {
        "from api.http import VALUE\n"
    } else {
        "from api import VALUE\n"
    };
    vec![
        file("src/api/__init__.py", "VALUE = 1\n"),
        file("src/api/http.py", "VALUE = 1\n"),
        file("src/app/main.py", import),
    ]
}

fn prod_test_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "from tests.helper import VALUE\n"
    } else {
        ""
    };
    vec![
        file("src/app/main.py", format!("{import}VALUE = 1\n")),
        file("src/tests/helper.py", "VALUE = 1\n"),
        file("src/app/peer.py", "VALUE = 1\n"),
    ]
}

fn forbidden_files(depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "from infrastructure.store import VALUE\n"
    } else {
        ""
    };
    vec![
        file("src/domain/domain.py", format!("{import}VALUE = 1\n")),
        file("src/infrastructure/store.py", "VALUE = 1\n"),
    ]
}
