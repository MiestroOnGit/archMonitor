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
        fs::write(project.0.path().join("archmonitor.yaml"), RULES).unwrap();
        project.write("b.py", TOTAL);
        project.write("c.py", TOTAL);
        project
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
