//! How `no_duplicate_code` works with a baseline and with `check --base`.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const RULES: &str =
    "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_duplicate_code: { min_tokens: 25 }\n";

struct Project(TempDir);

impl Project {
    /// `src/b.py` and `src/c.py` hold the same function.
    fn new() -> Self {
        let project = Self(TempDir::new().unwrap());
        fs::create_dir(project.0.path().join("src")).unwrap();
        project.write_rules(RULES);
        project.write("b.py", TOTAL);
        project.write("c.py", TOTAL);
        project
    }

    fn write_rules(&self, rules: &str) {
        fs::write(self.0.path().join("archmonitor.yaml"), rules).unwrap();
    }

    fn write(&self, name: &str, contents: &str) {
        fs::write(self.0.path().join("src").join(name), contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.0.path()).args(identity).args(args);
        // A hook that runs the tests must not lend them its repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            command.env_remove(name);
        }
        assert!(command.output().unwrap().status.success(), "git {args:?}");
    }

    fn commit(&self) {
        self.git(&["init", "-q", "-b", "main"]);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "state"]);
    }

    fn run(&self, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path()).args(args).assert()
    }
}

const TOTAL: &str = "def total(numbers):\n    result = 0\n    for n in numbers:\n        if n > 0:\n            result = result + n\n    return round(result, 2)\n";

#[test]
fn the_baseline_counts_the_copies_in_each_file() {
    let project = Project::new();
    project.run(&["baseline"]).success();
    project.run(&["check"]).success();
    project.write("c.py", &TOTAL.repeat(2));
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("error no_duplicate_code src/b.py:1"));

    project.run(&["baseline"]).success();
    project.write("c.py", TOTAL);
    project.run(&["check"]).success();
}

#[test]
fn one_copy_less_is_no_new_finding() {
    let project = Project::new();
    project.write("a.py", TOTAL);
    project.run(&["baseline"]).success();
    project.commit();
    project.write("a.py", "");
    project.run(&["check"]).success();
    project.run(&["check", "--base", "main"]).success();
}

/// Lines that no other name gives.
fn lines(name: &str) -> String {
    let lines = 0..5;
    lines
        .map(|n| format!("{name}{n} = {name}({n}, {n})\n"))
        .collect()
}

#[test]
fn the_copies_that_are_left_may_share_more_than_the_lost_one_did() {
    for extra in [lines("x"), "x = 1\ny = x\n".to_string()] {
        let project = Project::new();
        project.write("a.py", TOTAL);
        for name in ["b.py", "c.py"] {
            project.write(name, &format!("{TOTAL}{extra}"));
        }
        project.run(&["baseline"]).success();
        project.commit();
        fs::remove_file(project.0.path().join("src/a.py")).unwrap();
        project.run(&["check"]).success();
        project.run(&["check", "--base", "main"]).success();
    }
}

#[test]
fn the_copies_that_are_left_may_have_other_accepted_code() {
    let project = Project::new();
    project.write("a.py", TOTAL);
    for (name, word) in [("b.py", "left"), ("c.py", "right")] {
        let between: String = (0..5).map(|_| lines(word)).collect();
        project.write(name, &format!("{TOTAL}{between}{}", lines("x")));
    }
    project.run(&["baseline"]).success();
    project.commit();
    fs::remove_file(project.0.path().join("src/a.py")).unwrap();
    project.run(&["check"]).success();
    project.run(&["check", "--base", "main"]).success();
}

#[test]
fn a_new_name_for_a_file_with_a_part_is_no_new_finding() {
    let project = Project::new();
    let long = format!("{}{TOTAL}{}", lines("x"), lines("y"));
    project.write("a.py", &long);
    project.write("b.py", &long);
    fs::remove_file(project.0.path().join("src/c.py")).unwrap();
    project.write("0.py", TOTAL);
    project.commit();
    project.git(&["mv", "src/0.py", "src/z.py"]);
    project.run(&["check", "--base", "main"]).success();
}

#[test]
fn a_copy_that_takes_more_of_the_code_is_reported() {
    let project = Project::new();
    let long = format!("{}{TOTAL}{}", lines("x"), lines("y"));
    project.write("a.py", &long);
    project.write("b.py", &long);
    project.run(&["baseline"]).success();
    project.write("c.py", &long);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("and the baseline accepted"));
}

#[test]
fn one_copy_more_is_new_for_a_change() {
    let project = Project::new();
    project.commit();
    project.write("d.py", TOTAL);
    let check = project.run(&["check", "--base", "main"]).code(1);
    check.stdout(contains("are also in src/c.py, src/d.py"));
}

#[test]
fn a_new_name_that_changes_the_order_is_no_new_finding() {
    let project = Project::new();
    project.commit();
    project.git(&["mv", "src/b.py", "src/z.py"]);
    project.run(&["check", "--base", "main"]).success();
}

#[test]
fn a_renamed_copy_is_no_new_copy() {
    let project = Project::new();
    project.commit();
    project.git(&["mv", "src/c.py", "src/d.py"]);
    project.run(&["check", "--base", "main"]).success();
    project.write("e.py", TOTAL);
    let check = project.run(&["check", "--base", "main"]).code(1);
    check.stdout(contains("are also in src/d.py, src/e.py"));
}

/// Code of about `size` tokens that no other name gives.
fn code(name: &str, size: usize) -> String {
    let lines = 0..size / 10;
    lines
        .map(|n| format!("{name}{n} = {name}({n}, {n})\n"))
        .collect()
}

/// Check a change after the baseline was written, and against the commit before it.
fn check_change(files: &[(&str, String)], change: &[(&str, String)]) -> [Assert; 2] {
    let project = Project::new();
    project.write("b.py", "");
    project.write("c.py", "");
    for (name, contents) in files {
        project.write(name, contents);
    }
    project.run(&["baseline"]).success();
    project.commit();
    for (name, contents) in change {
        project.write(name, contents);
    }
    [
        project.run(&["check"]),
        project.run(&["check", "--base", "main"]),
    ]
}

fn passes(files: &[(&str, String)], change: &[(&str, String)]) {
    for check in check_change(files, change) {
        check.success();
    }
}

#[test]
fn a_copy_may_go_where_the_same_files_share_other_code() {
    let (total, pick) = (code("total", 40), code("pick", 40));
    let own = |name: &str| code(name, 60);
    let file = |name: &str| format!("{total}{}{pick}", own(name));
    let files = [
        ("a.py", file("a")),
        ("b.py", file("b")),
        ("c.py", file("c")),
    ];
    passes(&files, &[("a.py", format!("{}{pick}", own("a")))]);
}

#[test]
fn what_is_left_may_fall_into_other_blocks() {
    let (f, m, g) = (code("f", 30), code("m", 40), code("g", 30));
    let (all, ends) = (format!("{f}{m}{g}"), format!("{f}{g}"));
    let files = [
        ("a.py", all.clone()),
        ("c.py", all),
        ("h.py", ends.clone()),
        ("j.py", ends),
    ];
    passes(&files, &[("c.py", String::new())]);

    let (a, b, x, y) = (code("a", 30), code("b", 40), code("x", 30), code("y", 30));
    let start = |code: &str| code.lines().next().unwrap().to_string() + "\n";
    let files = [
        ("a.py", format!("{a}{x}")),
        ("b.py", format!("{a}{}{b}", start(&x))),
        ("c.py", format!("{a}{}{b}", start(&y))),
        ("e.py", format!("{a}{y}")),
    ];
    passes(&files, &[("a.py", String::new())]);
}

#[test]
fn two_findings_may_lose_a_copy_each() {
    let (f, g) = (code("f", 30), code("g", 40));
    let own = |name: &str| code(name, 60);
    let both = |name: &str| format!("{f}{}{g}", own(name));
    let files = [
        ("a.py", both("a")),
        ("b.py", both("b")),
        ("c.py", f.clone()),
        ("d.py", g.clone()),
    ];
    let change = [
        ("d.py", String::new()),
        ("b.py", format!("{}{g}", own("b"))),
    ];
    passes(&files, &change);
}

#[test]
fn a_lost_copy_makes_no_room_for_other_code() {
    let (f, new) = (code("f", 40), code("new", 40));
    let files = [
        ("a.py", f.clone()),
        ("b.py", f.clone()),
        ("c.py", f.clone()),
    ];
    let change = [("a.py", new.clone()), ("b.py", format!("{f}{new}"))];
    for check in check_change(&files, &change) {
        check.code(1).stdout(contains("1 error(s)"));
    }
    // Nor for one more copy of the same code in a file that had one.
    let change = [("a.py", String::new()), ("b.py", f.repeat(2))];
    for check in check_change(&files, &change) {
        check.code(1);
    }
}

#[test]
fn an_ignore_comment_at_any_copy_accepts_all_of_them() {
    let comment = "# archmonitor:ignore no_duplicate_code -- kept apart on purpose\n";
    let project = Project::new();
    project.write("a.py", &format!("{comment}{TOTAL}"));
    let accepted = || contains("0 error(s), 0 warning(s) in 3 file(s), 1 suppressed");
    project.run(&["check"]).success().stdout(accepted());
    // The others get larger.
    for name in ["b.py", "c.py"] {
        project.write(name, &format!("{TOTAL}x = 1\ny = x\n"));
    }
    project.commit();
    let check = project.run(&["check"]).success();
    check.stdout(accepted());
    project.git(&["mv", "src/a.py", "src/z.py"]);
    project.run(&["check"]).success().stdout(accepted());
    project.run(&["check", "--base", "main"]).success();
}

/// Another version of `code`, with a new line in place of every fifth one.
fn edited(code: &str) -> String {
    let lines = code.lines().enumerate();
    lines
        .map(|(at, line)| match at % 5 {
            4 => format!("other{at} = {at}\n"),
            _ => format!("{line}\n"),
        })
        .collect()
}

#[test]
fn accepted_code_makes_no_room_for_a_version_of_it() {
    let known = code("f", 200);
    for growth in ["", "baseline: { growth: any }\n"] {
        let project = Project::new();
        project.write_rules(&format!("{RULES}{growth}"));
        let file = |name: &str, new: &str| format!("{known}{}{new}", code(name, 60));
        project.write("b.py", &file("b", ""));
        project.write("c.py", &file("c", ""));
        project.run(&["baseline"]).success();
        project.commit();
        // Other code that is smaller fits the record by its size.
        for new in [edited(&known), code("new", 100), code("new", 200)] {
            for name in ["b", "c"] {
                project.write(&format!("{name}.py"), &file(name, &new));
            }
            project
                .run(&["check"])
                .code(1)
                .stdout(contains("1 error(s)"));
            project.run(&["check", "--base", "main"]).code(1);
        }
    }
}

#[test]
fn small_steps_do_not_add_up() {
    let whole = code("f", 400);
    let lines: Vec<&str> = whole.split_inclusive('\n').collect();
    let step = |project: &Project, count: usize| {
        for name in ["b.py", "c.py"] {
            project.write(name, &lines[..count].concat());
        }
    };
    // With the baseline written again after each step.
    let project = Project::new();
    step(&project, 30);
    project.run(&["baseline"]).success();
    project.commit();
    step(&project, 32);
    project.run(&["check"]).success();
    project.run(&["baseline"]).success();
    step(&project, 34);
    let check = project.run(&["check"]).code(1);
    check.stdout(contains("and the baseline accepted"));

    // With a commit after each step, and the first baseline.
    project.git(&["checkout", "-q", "archmonitor.baseline.json"]);
    step(&project, 32);
    project.run(&["check", "--base", "main"]).success();
    project.git(&["commit", "-q", "-a", "-m", "step"]);
    step(&project, 34);
    let check = project.run(&["check", "--base", "main"]).code(1);
    check.stdout(contains("before this change"));
}

#[test]
fn an_accepted_copy_may_fall_into_two() {
    let known = code("f", 120);
    let half = known.lines().count() / 2;
    let split = |name: &str| {
        let lines: Vec<&str> = known.split_inclusive('\n').collect();
        let (start, end) = lines.split_at(half);
        format!("{}{}{}", start.concat(), code(name, 90), end.concat())
    };
    let files = [("b.py", known.clone()), ("c.py", known.clone())];
    passes(&files, &[("b.py", split("b")), ("c.py", split("c"))]);
}

#[test]
fn the_message_names_only_some_of_many_files() {
    let project = Project::new();
    for n in 10..22 {
        project.write(&format!("m{n}.py"), TOTAL);
    }
    let check = project.run(&["check"]).code(1);
    let check = check.stdout(contains("src/m18.py, and 3 more file(s); the other"));
    check.stdout(contains("at src/m21.py:1 to line 6"));
}
