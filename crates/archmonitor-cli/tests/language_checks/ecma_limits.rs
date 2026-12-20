use super::super::harness::{
    brace_function, cyclo_brace_ifs, file, nested_brace_ifs, repeated_lines, Case,
};
use super::{fail, pass, Dialect};

pub fn type_cases(dialect: &Dialect) -> Vec<Case> {
    vec![
        fail(
            dialect,
            "no_nested_types",
            "nested-class",
            "  no_nested_types: true\n",
            vec![file(
                &dialect.path("src/app/outer"),
                "export class Outer { run() { class Inner {} } }\n",
            )],
        ),
        pass(
            dialect,
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            vec![file(
                &dialect.path("src/app/outer"),
                "export class Outer {}\nclass Sibling {}\n",
            )],
        ),
        fail(
            dialect,
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            vec![file(
                &dialect.path("src/app/types"),
                "class A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            dialect,
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            vec![file(
                &dialect.path("src/app/types"),
                "class A {}\nclass B {}\n",
            )],
        ),
        fail(
            dialect,
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            vec![file(
                &dialect.path("src/app/types"),
                "class A {}\nclass B {}\nclass C {}\n",
            )],
        ),
        pass(
            dialect,
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            vec![file(
                &dialect.path("src/app/types"),
                "class A {}\nclass B {}\n",
            )],
        ),
    ]
}

pub fn limit_cases(dialect: &Dialect) -> Vec<Case> {
    let mut cases = file_limit_cases(dialect);
    cases.extend(function_limit_cases(dialect));
    cases
}

fn file_limit_cases(dialect: &Dialect) -> Vec<Case> {
    vec![
        fail(
            dialect,
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            vec![file(
                &dialect.path("src/app/long"),
                repeated_lines("export const n = 1;", 12),
            )],
        ),
        pass(
            dialect,
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file(
                &dialect.path("src/app/short"),
                "export const n = 1;\n",
            )],
        ),
        fail(
            dialect,
            "max_function_lines",
            "long-function",
            "  max_function_lines: 5\n",
            vec![file(
                &dialect.path("src/app/work"),
                brace_function("function work()", "  const n = 1;", 8),
            )],
        ),
        pass(
            dialect,
            "max_function_lines",
            "short-function",
            "  max_function_lines: 5\n",
            vec![file(
                &dialect.path("src/app/work"),
                "function work() { return 1; }\n",
            )],
        ),
    ]
}

fn function_limit_cases(dialect: &Dialect) -> Vec<Case> {
    let header = if dialect.typed {
        "function work(n: number)"
    } else {
        "function work(n)"
    };
    vec![
        fail(
            dialect,
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            vec![file(
                &dialect.path("src/app/work"),
                nested_brace_ifs(header, 3, ""),
            )],
        ),
        pass(
            dialect,
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            vec![file(
                &dialect.path("src/app/work"),
                nested_brace_ifs(header, 1, ""),
            )],
        ),
        fail(
            dialect,
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                &dialect.path("src/app/work"),
                cyclo_brace_ifs(header, 4, "  "),
            )],
        ),
        pass(
            dialect,
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                &dialect.path("src/app/work"),
                cyclo_brace_ifs(header, 1, "  "),
            )],
        ),
    ]
}
