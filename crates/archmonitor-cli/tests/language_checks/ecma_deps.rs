use super::super::harness::{file, Case};
use super::{fail, pass, Dialect};

pub fn dependency_cases(dialect: &Dialect) -> Vec<Case> {
    let mut cases = graph_dependency_cases(dialect);
    cases.extend(boundary_dependency_cases(dialect));
    cases
}

fn graph_dependency_cases(dialect: &Dialect) -> Vec<Case> {
    vec![
        fail(
            dialect,
            "package_dependency_direction",
            "upward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file(&dialect.path("src/api/api"), "export const api = 1;\n"),
                file(
                    &dialect.path("src/domain/domain"),
                    "import { api } from '../api/api';\nexport const domain = api;\n".to_string(),
                ),
            ],
        ),
        pass(
            dialect,
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file(
                    &dialect.path("src/api/api"),
                    "import { domain } from '../domain/domain';\nexport const api = domain;\n",
                ),
                file(
                    &dialect.path("src/domain/domain"),
                    "export const domain = 1;\n",
                ),
            ],
        ),
        fail(
            dialect,
            "no_package_cycles",
            "two-cycle",
            "  no_package_cycles: true\n",
            cycle_files(dialect, true),
        ),
        pass(
            dialect,
            "no_package_cycles",
            "one-way",
            "  no_package_cycles: true\n",
            cycle_files(dialect, false),
        ),
        fail(
            dialect,
            "max_package_fan_out",
            "three-targets",
            "  max_package_fan_out: 2\n",
            fan_files(dialect, 3),
        ),
        pass(
            dialect,
            "max_package_fan_out",
            "two-targets",
            "  max_package_fan_out: 2\n",
            fan_files(dialect, 2),
        ),
    ]
}

fn boundary_dependency_cases(dialect: &Dialect) -> Vec<Case> {
    vec![
        fail(
            dialect,
            "no_internal_imports",
            "non-entry",
            "  no_internal_imports: true\n",
            internal_files(dialect, true),
        ),
        pass(
            dialect,
            "no_internal_imports",
            "index-entry",
            "  no_internal_imports: true\n",
            internal_files(dialect, false),
        ),
        fail(
            dialect,
            "no_production_depends_on_test",
            "src-imports-tests",
            "  no_production_depends_on_test: true\n",
            prod_test_files(dialect, true),
        ),
        pass(
            dialect,
            "no_production_depends_on_test",
            "src-only",
            "  no_production_depends_on_test: true\n",
            prod_test_files(dialect, false),
        ),
        fail(
            dialect,
            "forbidden_dependencies",
            "domain-to-infra",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(dialect, true),
        ),
        pass(
            dialect,
            "forbidden_dependencies",
            "domain-only",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(dialect, false),
        ),
    ]
}

fn cycle_files(dialect: &Dialect, cycle: bool) -> Vec<(String, String)> {
    let back = if cycle {
        "import { a } from '../a/mod';\nexport const b = a;\n".to_string()
    } else {
        "export const b = 1;\n".into()
    };
    vec![
        file(
            &dialect.path("src/a/mod"),
            "import { b } from '../b/mod';\nexport const a = b;\n",
        ),
        file(&dialect.path("src/b/mod"), back),
    ]
}

fn fan_files(dialect: &Dialect, count: usize) -> Vec<(String, String)> {
    let imports: String = (0..count)
        .map(|index| format!("import {{ n as n{index} }} from '../p{index}/mod';\n"))
        .collect();
    let mut files = vec![file(
        &dialect.path("src/app/mod"),
        format!("{imports}export const app = 1;\n"),
    )];
    for index in 0..count {
        files.push(file(
            &dialect.path(&format!("src/p{index}/mod")),
            "export const n = 1;\n",
        ));
    }
    files
}

fn internal_files(dialect: &Dialect, internal: bool) -> Vec<(String, String)> {
    let target = if internal { "http" } else { "index" };
    let import_path = if internal {
        format!("../api/{target}")
    } else {
        "../api".into()
    };
    vec![
        file(
            &format!("src/api/{}", dialect.index),
            "export const client = 1;\n",
        ),
        file(&dialect.path("src/api/http"), "export const http = 1;\n"),
        file(
            &dialect.path("src/app/main"),
            format!("import {{ client }} from '{import_path}';\nexport const app = client;\n"),
        ),
    ]
}

fn prod_test_files(dialect: &Dialect, depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "import { helper } from '../tests/helper';\nexport const app = helper;\n"
    } else {
        "export const app = 1;\n"
    };
    vec![
        file(&dialect.path("src/app/main"), import),
        file(
            &dialect.path("src/tests/helper"),
            "export const helper = 1;\n",
        ),
        file(&dialect.path("src/app/peer"), "export const peer = 1;\n"),
    ]
}

fn forbidden_files(dialect: &Dialect, depends: bool) -> Vec<(String, String)> {
    let import = if depends {
        "import { store } from '../infrastructure/store';\nexport const domain = store;\n"
    } else {
        "export const domain = 1;\n"
    };
    vec![
        file(&dialect.path("src/domain/domain"), import),
        file(
            &dialect.path("src/infrastructure/store"),
            "export const store = 1;\n",
        ),
    ]
}
