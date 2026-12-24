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
            "src/a.py:3 6 line(s) with 31 tokens are also in src/b.py, src/c.py; the other copies have 62 tokens in all\n  at src/b.py:1 to line 8\n  at src/c.py:2 to line 7\n",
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
    project.reports("src/a.py:4 6 line(s) with 31 tokens are also in src/b.py, src/c.py; the other copies have 62 tokens in all\n");
}

#[test]
fn a_part_of_a_copy_at_a_third_place_is_reported() {
    let lines = |name: &str| -> String {
        let lines = 0..5;
        lines
            .map(|n| format!("{name}{n} = {name}({n})\n"))
            .collect()
    };
    let long = format!("{}{}{}", lines("x"), total("total"), lines("y"));
    Project::new("")
        .write("src/a.py", &long)
        .write("src/b.py", &long)
        .write("src/c.py", &total("total"))
        .run("check")
        .code(1)
        .stdout(contains(
            "src/a.py:1 16 line(s) with 91 tokens are also in src/b.py, src/c.py; the other copies have 122 tokens in all\n  at src/b.py:1 to line 16\n  at src/c.py:1 to line 6\n",
        ).and(contains("1 error(s)")));
}

#[test]
fn texts_with_an_escape_are_compared_whole() {
    let python = |word: &str| -> String {
        let lines = 0..9;
        lines.map(|n| format!("say(\"{word} {n}\\n\")\n")).collect()
    };
    let kotlin = |first: u8| -> String {
        let letters = (0..9).map(|n| char::from(first + n));
        let lines: String = letters.map(|it| format!("    say('{it}')\n")).collect();
        format!("fun all() {{\n{lines}}}\n")
    };
    let project = Project::new("");
    project.write("src/a.py", &python("left"));
    project.write("src/b.py", &python("right"));
    project.write("src/a.kt", &kotlin(b'a'));
    project.write("src/b.kt", &kotlin(b'n')).passes();
    project.write("src/b.py", &python("left"));
    project.reports("src/a.py:1 9 line(s)");
}

#[test]
fn ignore_names_reports_exact_copies_of_plain_code_too() {
    let fields: String = (0..12).map(|n| format!("name_{n} = other_{n}\n")).collect();
    Project::new("ignore_names: true")
        .write("src/a.py", &fields)
        .write("src/b.py", &fields)
        .reports("src/a.py:1 12 line(s) with 36 tokens");
    // Lines that only look alike are a table.
    Project::new("ignore_names: true")
        .write("src/a.py", &fields)
        .write("src/b.py", &fields.replace("other", "value"))
        .passes();
}

#[test]
fn lists_of_similar_statements_are_no_copies() {
    let project = |files: &[(&str, String)]| {
        let project = Project::new("ignore_names: true");
        project.write(
            "archmonitor.yaml",
            "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_duplicate_code: { ignore_names: true }\n",
        );
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    };
    let list = |line: &dyn Fn(u32) -> String| -> String { (0..60).map(line).collect() };
    let arguments = list(&|n| {
        format!("parser.add_argument(\"--option-{n}\", type=int, default={n}, help=\"Set {n}\")\n")
    });
    let routes = list(&|n| {
        format!("router.get(\"/path{n}\", (req, res) => handler{n}(req, res, \"{n}\"));\n")
    });
    let labels = |word: &str| {
        format!(
            "NAMES = {{\n{}}}\n",
            list(&|n| format!("    \"{word}{n}\": {n},\n"))
        )
    };
    let pairs = |word: &str| {
        let lines = list(&|n| format!("    (\"{word}{n}\", {word}_{n}, {n}),\n"));
        format!("PAIRS = [\n{lines}]\n")
    };
    project(&[("src/cli.py", arguments)]).passes();
    project(&[("src/routes.js", routes)]).passes();
    project(&[("src/a.py", labels("left")), ("src/b.py", labels("right"))]).passes();
    project(&[("src/a.py", pairs("left")), ("src/b.py", pairs("right"))]).passes();
}

#[test]
fn the_names_of_the_files_do_not_matter() {
    let lines = |name: &str| format!("{name}1 = {name}(1)\n{name}2 = {name}(2)\n");
    let long = format!("{}{}{}", lines("x"), total("total"), lines("y"));
    for third in ["src/z.py", "src/0.py"] {
        Project::new("")
            .write("src/a.py", &long)
            .write("src/b.py", &long)
            .write(third, &total("total"))
            .run("check")
            .code(1)
            .stdout(contains("src/a.py:1 10 line(s) with 55 tokens").and(contains("1 error(s)")));
    }
}

#[test]
fn an_added_line_leaves_one_finding() {
    let both = format!(
        "{}{}",
        total("first"),
        total("second").replace("n > 0", "0 < n")
    );
    let line = "    return round(result, 2)\n";
    let more = both.replacen(line, &format!("{line}    audit(result, 2)\n"), 1);
    Project::new("")
        .write("src/a.py", &more)
        .write("src/b.py", &both)
        .run("check")
        .code(1)
        .stdout(contains("src/a.py:1 13 line(s)").and(contains("1 error(s)")));
}

#[test]
fn copies_are_an_error_only_if_a_config_asks_for_one_at_their_length() {
    let project = Project::new("");
    let config = |severity: &str, min: u32| {
        format!("version: 1\nseverity: {severity}\nrules:\n  no_duplicate_code: {{ min_tokens: {min} }}\n")
    };
    project.write("archmonitor.yaml", &config("error", 100));
    project.write("src/strict/archmonitor.yaml", &config("warn", 25));
    project.write("src/strict/b.py", &total("total"));
    for (path, other) in [("src/a.py", "src/z.py"), ("src/z.py", "src/a.py")] {
        let _ = fs::remove_file(project.0.path().join(other));
        project.write(path, &total("total"));
        project
            .run("check")
            .success()
            .stdout(contains("warn no_duplicate_code"));
    }
    project.write("archmonitor.yaml", &config("error", 30));
    project.reports("src/strict/b.py:1");
}

#[test]
fn ignore_names_in_some_files_gives_one_finding() {
    let project = Project::new("");
    project.write(
        "archmonitor.yaml",
        "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_duplicate_code: { min_tokens: 25 }\noverrides:\n  - paths: ['src/x/**']\n    rules:\n      no_duplicate_code: { ignore_names: true }\n",
    );
    for path in ["src/x/a.py", "src/x/b.py", "src/z.py"] {
        project.write(path, &total("total"));
    }
    project
        .run("check")
        .code(1)
        .stdout(contains("tokens are also in src/x/b.py, src/z.py").and(contains("1 error(s)")));
}

#[test]
fn a_file_with_a_lower_limit_hides_no_longer_copy() {
    let lines: String = (0..8).map(|n| format!("x{n} = f{n}(y{n})\n")).collect();
    let project = Project::new("");
    let config = |min: u32| {
        format!(
            "version: 1\nseverity: error\nrules:\n  no_duplicate_code: {{ min_tokens: {min} }}\n"
        )
    };
    project.write("archmonitor.yaml", &config(60));
    project.write("src/strict/archmonitor.yaml", &config(25));
    let long = format!("{}{lines}", total("total"));
    project.write("src/b.py", &long).write("src/c.py", &long);
    project.write("src/strict/a.py", &total("total"));
    project.reports("src/b.py:1 14 line(s) with 79 tokens are also in src/c.py, src/strict/a.py");
}

#[test]
fn files_with_another_limit_are_compared_by_the_lower_one() {
    let project = Project::new("");
    let nested = |min: u32| {
        let rule = format!("no_duplicate_code: {{ min_tokens: {min} }}");
        project.write(
            "src/strict/archmonitor.yaml",
            &format!("version: 1\nrules:\n  {rule}\n"),
        );
    };
    project.write("src/a.py", &total("total"));
    project.write("src/strict/b.py", &total("total"));
    for min in [20, 60] {
        nested(min);
        project.reports("src/a.py:1 6 line(s) with 31 tokens are also in src/strict/b.py\n");
    }
    project.write("src/strict/c.py", &total("total"));
    fs::remove_file(project.0.path().join("src/a.py")).unwrap();
    project.passes();
}

#[test]
fn a_limit_that_no_file_reaches_takes_no_time() {
    let project = Project::new("");
    project.write(
        "archmonitor.yaml",
        "version: 1\nrules:\n  no_duplicate_code: { min_tokens: 9223372036854775807 }\n",
    );
    project.write("src/a.py", &total("total")).passes();
}

#[test]
fn a_rust_test_module_in_its_own_file_is_test_code() {
    let project = Project::new("");
    project.write("src/lib.rs", "mod a;\n#[cfg(test)]\nmod checks;\n");
    project.write("src/a.rs", RUST_TOTAL);
    project.write("src/checks.rs", RUST_TOTAL).passes();
    project.write("src/lib.rs", "mod a;\nmod checks;\n");
    project.reports("src/a.rs:1");
}

#[test]
fn a_very_short_block_is_rejected() {
    let project = Project::new("");
    project.write(
        "archmonitor.yaml",
        "version: 1\nrules:\n  no_duplicate_code: { min_tokens: 5 }\n",
    );
    let message = contains("no_duplicate_code.min_tokens must be at least 20");
    project.run("check").failure().stderr(message);
}
