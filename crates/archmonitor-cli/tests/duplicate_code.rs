//! `no_duplicate_code` over whole projects.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const PASSED: &str = "0 error(s), 0 warning(s)";

struct Project(TempDir);

impl Project {
    /// `settings` are lines of the rule table, such as `ignore_names: true`.
    fn new(settings: &str) -> Self {
        let project = Self(TempDir::new().unwrap());
        let config = format!(
            "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_duplicate_code: {{ min_tokens: 25, {settings} }}\n"
        );
        project.write("archmonitor.yaml", &config);
        project
    }

    fn write(&self, relative: &str, contents: &str) -> &Self {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        self
    }

    fn run(&self, command: &str) -> Assert {
        cargo_bin_cmd!("archmonitor")
            .current_dir(self.0.path())
            .arg(command)
            .assert()
    }

    fn passes(&self) {
        self.run("check").success().stdout(contains(PASSED));
    }

    fn reports(&self, lines: &str) {
        self.run("check")
            .code(1)
            .stdout(contains(format!("error no_duplicate_code {lines}")));
    }
}

/// A Python function of 6 lines and 31 tokens.
fn total(name: &str) -> String {
    format!(
        "def {name}(numbers):\n    result = 0\n    for n in numbers:\n        if n > 0:\n            result = result + n\n    return round(result, 2)\n"
    )
}

const RUST_TOTAL: &str = "pub fn total(all: &[i32]) -> i32 {\n    let mut sum = 0;\n    for n in all {\n        if *n > 0 {\n            sum += n;\n        }\n    }\n    sum\n}\n";

#[test]
fn comments_and_line_breaks_do_not_hide_a_copy() {
    let changed = total("total").replace(
        "    result = 0\n",
        "    # Start at nothing.\n    result = 0\n\n",
    );
    Project::new("")
        .write("src/a.py", &format!("import os\n\n{}", total("total")))
        .write("src/b.py", &changed)
        .write("src/c.py", &format!("x = 1\n{}", total("total")))
        .reports(
            "src/a.py:3 6 line(s) with 31 tokens are also in src/b.py, src/c.py\n  at src/b.py:1 to line 8\n  at src/c.py:2 to line 7\n",
        );
}

#[test]
fn imports_are_no_copies() {
    let imports = "from a import (b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s, t)\n";
    Project::new("")
        .write("src/a.py", imports)
        .write("src/b.py", imports)
        .passes();
}

#[test]
fn a_copy_in_the_same_file_is_reported() {
    let twice = format!("{}\n{}", total("total"), total("total"));
    Project::new("")
        .write("src/a.py", &twice)
        .reports("src/a.py:1 6 line(s) with 31 tokens are also in the same file\n  at src/a.py:8 to line 13\n");
}

#[test]
fn renamed_copies_need_ignore_names() {
    let renamed = total("count").replace("result", "sum").replace('0', "1");
    let write = |project: Project| {
        project.write("src/a.py", &total("total"));
        project.write("src/b.py", &renamed);
        project
    };
    write(Project::new("")).passes();
    write(Project::new("ignore_names: true")).reports("src/a.py:1 6 line(s) with 31 tokens");
}

#[test]
fn test_code_is_skipped_by_default() {
    let write = |project: Project| {
        project.write("src/a.py", &total("total"));
        project.write("src/tests/test_a.py", &total("total"));
        project
    };
    write(Project::new("")).passes();
    write(Project::new("skip_tests: false")).reports("src/a.py:1");
}

#[test]
fn a_test_module_in_a_rust_file_is_test_code() {
    let tested = format!("#[cfg(test)]\nmod tests {{\n{RUST_TOTAL}}}\n");
    let write = |project: Project| {
        project.write("src/lib.rs", "mod a;\nmod b;\n");
        project.write("src/a.rs", RUST_TOTAL);
        project.write("src/b.rs", &tested);
        project
    };
    write(Project::new("")).passes();
    write(Project::new("skip_tests: false")).reports("src/a.rs:1");
}

#[test]
fn excluded_files_and_other_languages_are_not_compared() {
    let script = "export function total(all) {\n  let sum = 0;\n  for (const n of all) {\n    if (n > 0) {\n      sum += n;\n    }\n  }\n  return sum;\n}\n";
    Project::new("exclude: ['src/generated/**']")
        .write("src/a.py", &total("total"))
        .write("src/generated/b.py", &total("total"))
        .write("src/a.js", script)
        .write("src/b.ts", script)
        .passes();
}

#[test]
fn a_component_gives_the_lines_of_its_file() {
    let script = "function total(all) {\n  let sum = 0;\n  for (const n of all) {\n    if (n > 0) {\n      sum += n;\n    }\n  }\n  return sum;\n}\n";
    let component = format!("<template><p/></template>\n<script lang=\"ts\">\n{script}</script>\n");
    Project::new("")
        .write("src/a.vue", &component)
        .write("src/b.ts", script)
        .reports("src/a.vue:3 9 line(s) with 36 tokens are also in src/b.ts\n");
}

#[test]
fn an_ignore_comment_at_the_first_place_accepts_the_copies() {
    let ignored = format!(
        "# archmonitor:ignore no_duplicate_code -- kept apart on purpose\n{}",
        total("total")
    );
    Project::new("")
        .write("src/a.py", &ignored)
        .write("src/b.py", &total("total"))
        .passes();
}

#[test]
fn the_baseline_accepts_copies_until_there_is_another() {
    let project = Project::new("");
    project.write("src/a.py", &total("total"));
    project.write("src/b.py", &total("total"));
    project.run("baseline").success();
    let moved = format!("x = 1\n\n\n{}", total("total"));
    project.write("src/a.py", &moved).passes();
    project.write("src/c.py", &total("total"));
    project.reports("src/a.py:4 6 line(s) with 31 tokens are also in src/b.py, src/c.py\n");
}

#[test]
fn a_very_short_block_is_rejected() {
    let project = Project::new("");
    project.write(
        "archmonitor.yaml",
        "version: 1\nrules:\n  no_duplicate_code: { min_tokens: 5 }\n",
    );
    project.run("check").failure().stderr(
        contains("no_duplicate_code.min_tokens must be at least 20").and(contains("5").not()),
    );
}
