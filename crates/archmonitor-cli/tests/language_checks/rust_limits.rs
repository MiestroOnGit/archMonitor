use super::super::harness::{
    brace_function, comment_lines, cyclo_brace_ifs, nested_brace_ifs, repeated_lines, Case,
};
use super::{crate_files, crate_lib, fail, pass};

pub fn limit_cases() -> Vec<Case> {
    vec![
        fail(
            "max_lines_per_file",
            "long-file",
            "  max_lines_per_file: 10\n",
            crate_lib(repeated_lines("pub fn n() {}", 12)),
        ),
        pass(
            "max_lines_per_file",
            "short-file",
            "  max_lines_per_file: 10\n",
            crate_files(&[("src/lib.rs", "pub fn n() {}\n")]),
        ),
        pass(
            "max_lines_per_file",
            "comment-padded-file",
            "  max_lines_per_file: 10\n",
            crate_lib(format!("pub fn n() {{}}\n{}", comment_lines("//", 12))),
        ),
        fail(
            "max_lines_per_file",
            "counted-comments",
            "  max_lines_per_file:\n    max: 10\n    skip_comments: false\n",
            crate_lib(format!("pub fn n() {{}}\n{}", comment_lines("//", 12))),
        ),
        fail(
            "max_function_lines",
            "long-function",
            "  max_function_lines: 5\n",
            crate_lib(brace_function("pub fn work()", "    let n = 1;", 8)),
        ),
        pass(
            "max_function_lines",
            "short-function",
            "  max_function_lines: 5\n",
            crate_files(&[("src/lib.rs", "pub fn work() { let n = 1; let _ = n; }\n")]),
        ),
        fail(
            "max_nesting_depth",
            "deep-ifs",
            "  max_nesting_depth: 2\n",
            crate_lib(rust_nested(3)),
        ),
        pass(
            "max_nesting_depth",
            "shallow-if",
            "  max_nesting_depth: 2\n",
            crate_lib(rust_nested(1)),
        ),
        fail(
            "max_cyclomatic_complexity",
            "many-branches",
            "  max_cyclomatic_complexity: 3\n",
            crate_lib(cyclo_brace_ifs("pub fn work(n: i32) -> i32", 4, "    ")),
        ),
        pass(
            "max_cyclomatic_complexity",
            "one-branch",
            "  max_cyclomatic_complexity: 3\n",
            crate_lib(cyclo_brace_ifs("pub fn work(n: i32) -> i32", 1, "    ")),
        ),
    ]
}

fn rust_nested(depth: usize) -> String {
    nested_brace_ifs("pub fn work(n: i32) -> i32", depth, "")
        .replace("if (n > ", "if n > ")
        .replace(") {", " {")
}
