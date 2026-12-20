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
                "src/App/Long.cs",
                format!(
                    "namespace App;\nclass Long {{\n{}}}\n",
                    repeated_lines("  int n = 1;", 12)
                ),
            )],
        ),
        pass(
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            vec![file("src/App/Short.cs", "namespace App;\nclass Short {}\n")],
        ),
        fail(
            "max_function_lines",
            "long-method",
            "  max_function_lines: 5\n",
            vec![file("src/App/Work.cs", cs_method(&long_method()))],
        ),
        pass(
            "max_function_lines",
            "short-method",
            "  max_function_lines: 5\n",
            vec![file(
                "src/App/Work.cs",
                cs_method("  int Work() { return 1; }\n"),
            )],
        ),
        fail(
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/App/Work.cs",
                cs_method(&nested_brace_ifs("  int Work(int n)", 3, "  ")),
            )],
        ),
        pass(
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            vec![file(
                "src/App/Work.cs",
                cs_method(&nested_brace_ifs("  int Work(int n)", 1, "  ")),
            )],
        ),
        fail(
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                "src/App/Work.cs",
                cs_method(&cyclo_brace_ifs("  int Work(int n)", 4, "    ")),
            )],
        ),
        pass(
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            vec![file(
                "src/App/Work.cs",
                cs_method(&cyclo_brace_ifs("  int Work(int n)", 1, "    ")),
            )],
        ),
    ]
}

fn cs_method(method: &str) -> String {
    format!("namespace App;\npublic class Work {{\n{method}}}\n")
}

fn long_method() -> String {
    brace_function("  int Work()", "    int n = 1;", 8)
}
