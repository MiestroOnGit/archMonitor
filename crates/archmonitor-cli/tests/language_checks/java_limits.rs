use super::super::harness::{
    brace_function, cyclo_brace_ifs, file, nested_brace_ifs, repeated_lines, Case,
};
use super::{fail, pass};

pub fn limit_cases() -> Vec<Case> {
    vec![
        fail(
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            vec![file(
                "src/app/Long.java",
                format!(
                    "package app;\nclass Long {{\n{}}}\n",
                    repeated_lines("  int n = 1;", 12)
                ),
            )],
        ),
        pass(
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/app/Short.java", "package app;\nclass Short {}\n")],
        ),
        fail(
            "max_function_lines",
            "long-method",
            "  max_function_lines: 5\n",
            vec![file("src/app/Work.java", java_method(&long_method()))],
        ),
        pass(
            "max_function_lines",
            "short-method",
            "  max_function_lines: 5\n",
            vec![file(
                "src/app/Work.java",
                java_method("  int work() { return 1; }\n"),
            )],
        ),
        fail(
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/app/Work.java",
                java_method(&nested_brace_ifs("  int work(int n)", 3, "  ")),
            )],
        ),
        pass(
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/app/Work.java",
                java_method(&nested_brace_ifs("  int work(int n)", 1, "  ")),
            )],
        ),
        fail(
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                "src/app/Work.java",
                java_method(&cyclo_brace_ifs("  int work(int n)", 4, "    ")),
            )],
        ),
        pass(
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                "src/app/Work.java",
                java_method(&cyclo_brace_ifs("  int work(int n)", 1, "    ")),
            )],
        ),
    ]
}

fn java_method(method: &str) -> String {
    format!("package app;\npublic class Work {{\n{method}}}\n")
}

fn long_method() -> String {
    brace_function("  int work()", "    int n = 1;", 8)
}
