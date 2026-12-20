use super::super::harness::{
    brace_function, cyclo_brace_ifs, file, nested_brace_ifs, repeated_lines, Case,
};
use super::{fail, pass, Family};

pub fn type_cases(family: &Family) -> Vec<Case> {
    let nested = if family.cpp {
        "class Outer { class Inner {}; };\n"
    } else {
        "struct Outer { struct Inner { int x; } inner; };\n"
    };
    let top = if family.cpp {
        "class Outer {};\nclass Sibling {};\n"
    } else {
        "struct Outer { int x; };\nstruct Sibling { int y; };\n"
    };
    let three = if family.cpp {
        "class A {};\nclass B {};\nclass C {};\n"
    } else {
        "struct A { int x; };\nstruct B { int y; };\nstruct C { int z; };\n"
    };
    let two = if family.cpp {
        "class A {};\nclass B {};\n"
    } else {
        "struct A { int x; };\nstruct B { int y; };\n"
    };
    vec![
        fail(
            family,
            "no_nested_types",
            "nested-type",
            "  no_nested_types: true\n",
            vec![file(&family.src("src/app/outer"), nested)],
        ),
        pass(
            family,
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            vec![file(&family.src("src/app/outer"), top)],
        ),
        fail(
            family,
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            vec![file(&family.src("src/app/types"), three)],
        ),
        pass(
            family,
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            vec![file(&family.src("src/app/types"), two)],
        ),
        fail(
            family,
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            vec![file(&family.src("src/app/types"), three)],
        ),
        pass(
            family,
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            vec![file(&family.src("src/app/types"), two)],
        ),
    ]
}

pub fn limit_cases(family: &Family) -> Vec<Case> {
    vec![
        fail(
            family,
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            vec![long_source(family)],
        ),
        pass(
            family,
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file(&family.src("src/app/short"), "int n = 1;\n")],
        ),
        fail(
            family,
            "max_function_lines",
            "long-function",
            "  max_function_lines: 5\n",
            vec![file(
                &family.src("src/app/work"),
                brace_function("int work(void)", "  int n = 1;", 8),
            )],
        ),
        pass(
            family,
            "max_function_lines",
            "short-function",
            "  max_function_lines: 5\n",
            vec![file(
                &family.src("src/app/work"),
                "int work(void) { return 1; }\n",
            )],
        ),
        fail(
            family,
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            vec![file(
                &family.src("src/app/work"),
                nested_brace_ifs("int work(int n)", 3, ""),
            )],
        ),
        pass(
            family,
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            vec![file(
                &family.src("src/app/work"),
                nested_brace_ifs("int work(int n)", 1, ""),
            )],
        ),
        fail(
            family,
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                &family.src("src/app/work"),
                cyclo_brace_ifs("int work(int n)", 4, "  "),
            )],
        ),
        pass(
            family,
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                &family.src("src/app/work"),
                cyclo_brace_ifs("int work(int n)", 1, "  "),
            )],
        ),
    ]
}

fn long_source(family: &Family) -> (String, String) {
    file(
        &family.src("src/app/long"),
        repeated_lines("int n = 1;", 12),
    )
}
