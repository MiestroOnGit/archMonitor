//! `check --base` reports what a change makes worse, whatever it does to the rules.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const CONFIG: &str = "archmonitor.yaml";
const PASSED: &str = "0 error(s), 0 warning(s)";

/// A repository whose branch `main` has a function of 6 lines, with a limit of 10.
struct Repository(TempDir);

impl Repository {
    fn new(settings: &str) -> Self {
        let repository = Self::empty();
        repository.write(CONFIG, &config(10, settings));
        repository.write("src/a.py", &function("load", 6));
        repository.commit();
        repository.git(&["checkout", "-q", "-b", "change"]);
        repository
    }

    fn empty() -> Self {
        let repository = Self(TempDir::new().unwrap());
        repository.git(&["init", "-q", "-b", "main"]);
        repository
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.path()).args(identity).args(args);
        let output = without_hook(&mut command).output().unwrap();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {args:?}: {message}");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "state"]);
    }

    /// Commit on `main`, and start the branch again from there.
    fn commit_to_main(&self) {
        self.commit();
        self.git(&["branch", "-f", "main"]);
    }

    fn run(&self, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.path()).args(args).assert()
    }

    fn check(&self) -> Assert {
        self.run(&["check", "--base", "main"])
    }

    fn check_allowing(&self) -> Assert {
        self.run(&["check", "--base", "main", "--allow-loosened"])
    }
}

/// Git tells the commands of a hook which repository to use. A test that runs in one
/// must not touch that repository.
fn without_hook(command: &mut Command) -> &mut Command {
    let names = [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_COMMON_DIR",
    ];
    names
        .iter()
        .fold(command, |command, name| command.env_remove(name))
}

fn config(limit: u32, settings: &str) -> String {
    format!(
        "version: 1\nroots: [src]\nseverity: error\n{settings}rules:\n  max_function_lines: {limit}\n"
    )
}

fn function(name: &str, lines: usize) -> String {
    format!("def {name}():\n{}", "    x = 1\n".repeat(lines - 1))
}

#[test]
fn only_what_the_change_makes_worse_counts() {
    let repository = Repository::new("");
    repository.write("src/old.py", &function("old", 40));
    repository.commit_to_main();
    repository.write("src/b.py", &function("fine", 5));
    let known = contains(PASSED).and(contains("1 from before this change"));
    repository.check().success().stdout(known);

    // Neither a commit nor `git add` is needed.
    repository.write("src/b.py", &function("long", 31));
    repository.check().code(1).stdout(
        contains("function long has 31 line(s); maximum is 10\n")
            .and(contains("function old").not()),
    );
}

#[test]
fn a_known_finding_may_grow_by_the_allowance() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 100));
    repository.commit_to_main();
    repository.write("src/a.py", &function("load", 110));
    repository.check().success();
    repository.write("src/a.py", &function("load", 111));
    repository.check().code(1).stdout(contains(
        "function load has 111 line(s); maximum is 10, and it was 100 before this change",
    ));
}

#[test]
fn the_allowance_counts_from_the_baseline_of_the_base() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 100));
    repository.run(&["baseline"]).success();
    repository.write("src/a.py", &function("load", 108));
    repository.commit_to_main();
    repository.write("src/a.py", &function("load", 110));
    repository.check().success();
    repository.write("src/a.py", &function("load", 111));
    repository.check().code(1);

    // What is beyond the allowance already need not shrink.
    repository.write("src/a.py", &function("load", 200));
    repository.commit_to_main();
    repository.check().success();
    repository.write("src/a.py", &function("load", 201));
    repository.check().code(1);
}

#[test]
fn a_raised_limit_hides_nothing() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 31));
    repository.write(CONFIG, &config(50, ""));
    repository.run(&["check"]).success();
    let message = "function load has 31 line(s); maximum is 10; the changed config accepts it";
    repository.check().code(1).stdout(contains(message));
    let allowed = contains(format!("allowed max_function_lines src/a.py:1 {message}"))
        .and(contains(PASSED))
        .and(contains("1 allowed"));
    repository.check_allowing().success().stdout(allowed);
}

#[test]
fn a_lower_severity_and_an_exclude_hide_nothing() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 31));
    let warning = config(10, "").replace("severity: error", "severity: warn");
    repository.write(CONFIG, &warning);
    repository
        .check()
        .code(1)
        .stdout(contains("the changed config lowers it to a warning"));

    repository.write(CONFIG, &config(10, "exclude: [src/a.py]\n"));
    let message = contains("function load has 31 line(s)").and(contains("changed config accepts"));
    repository.check().code(1).stdout(message);
}

#[test]
fn a_nested_config_of_the_change_hides_nothing() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 31));
    repository.write(
        "src/archmonitor.yaml",
        "version: 1\nrules:\n  max_function_lines: 50\n",
    );
    repository.run(&["check"]).success();
    repository
        .check()
        .code(1)
        .stdout(contains("the changed config accepts it"));
}

#[test]
fn a_regenerated_baseline_hides_nothing() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 31));
    repository.run(&["baseline"]).success();
    repository.run(&["check"]).success();
    repository
        .check()
        .code(1)
        .stdout(contains("the changed baseline accepts it"));
    repository.check_allowing().success();
}

#[test]
fn a_new_ignore_comment_is_reported() {
    let repository = Repository::new("");
    let comment = "# archmonitor:ignore max_function_lines -- generated\n";
    let ignored = |name| format!("{comment}{}", function(name, 31));
    repository.write("src/a.py", &ignored("load"));
    repository.run(&["check"]).success();
    let message = "function load has 31 line(s); maximum is 10; a new comment accepts it";
    repository.check().code(1).stdout(contains(message));
    repository.check_allowing().success();

    // Once merged, it is an old one, and a copy of it is new.
    repository.commit_to_main();
    repository.check().success();
    repository.write("src/a.py", &(ignored("other") + &ignored("load")));
    let output = contains("function other").and(contains("function load").not());
    repository.check().code(1).stdout(output);
}

#[test]
fn the_base_decides_how_strict_the_check_is() {
    let report = "change_check:\n  loosened_rules: report\n  ignore_comments: report\n";
    let repository = Repository::new("");
    let long = function("load", 31);
    repository.write("src/a.py", &long);
    repository.write(CONFIG, &config(50, report));
    repository.check().code(1);

    let repository = Repository::new(report);
    repository.write("src/a.py", &long);
    repository.check().code(1);
    repository.write(CONFIG, &config(50, ""));
    repository.check().success().stdout(contains("1 allowed"));
    repository.write(CONFIG, &config(10, report));
    let ignored = format!("# archmonitor:ignore max_function_lines -- x\n{long}");
    repository.write("src/a.py", &ignored);
    repository.check().success().stdout(contains("1 allowed"));
}

#[test]
fn a_config_change_that_hides_nothing_is_a_note() {
    let repository = Repository::new("");
    repository.write(CONFIG, &config(50, ""));
    let note = "this change edits the config, and that hides no new finding";
    repository.check().success().stdout(contains(note));
}

#[test]
fn stricter_rules_count_for_new_code_only() {
    let repository = Repository::new("");
    repository.write(CONFIG, &config(5, ""));
    repository.write("src/b.py", &function("late", 7));
    let output = contains("function late").and(contains("function load").not());
    repository.check().code(1).stdout(output);
}

#[test]
fn a_lower_limit_does_not_hide_what_broke_the_old_one() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 10));
    repository.commit_to_main();
    repository.write(CONFIG, &config(5, ""));
    repository.write("src/a.py", &function("load", 11));
    let message = contains("function load has 11 line(s); maximum is 10\n");
    repository.check().code(1).stdout(message);
}

#[test]
fn a_renamed_file_keeps_its_findings() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 40));
    repository.commit_to_main();
    fs::rename(
        repository.path().join("src/a.py"),
        repository.path().join("src/b.py"),
    )
    .unwrap();
    repository.check().success();
    let mut status = Command::new("git");
    let status = without_hook(&mut status)
        .current_dir(repository.path())
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    // The index of the user has no trace of the check.
    assert_eq!(
        String::from_utf8_lossy(&status.stdout),
        " D src/a.py\n?? src/b.py\n"
    );
}

#[test]
fn a_renamed_copy_is_no_new_copy() {
    let repository = Repository::empty();
    let rules = "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_duplicate_code: { min_tokens: 40 }\n";
    repository.write(CONFIG, rules);
    let copy = function("load", 40).replace(" = ", " = other + ");
    repository.write("src/a.py", &copy);
    repository.write("src/b.py", &copy);
    repository.commit();
    repository.git(&["mv", "src/b.py", "src/c.py"]);
    repository.check().success();
    repository.write("src/d.py", &copy);
    let third = contains("are also in src/c.py, src/d.py");
    repository.check().code(1).stdout(third);
}

#[test]
fn a_cycle_that_grows_names_the_new_dependencies() {
    let repository = Repository::empty();
    let rules = "version: 1\nroots: [.]\nseverity: error\nrules:\n  no_package_cycles: true\n";
    repository.write(CONFIG, rules);
    repository.write("a/x.py", "import b.x\n");
    repository.write("b/x.py", "import a.x\n");
    repository.write("c/x.py", "");
    repository.commit();
    repository.check().success();
    repository.write("b/x.py", "import a.x\nimport c.x\n");
    repository.write("c/x.py", "import a.x\n");
    repository
        .check()
        .code(1)
        .stdout(contains("; new in this change: b -> c, c -> a"));
}

#[test]
fn a_project_below_the_repository_root_works() {
    let repository = Repository::empty();
    repository.write(".gitignore", "generated/\n");
    repository.write("app/archmonitor.yaml", &config(10, ""));
    repository.write("app/src/a.py", &function("load", 40));
    repository.commit();
    repository.write("app/src/generated/b.py", &function("made", 40));
    let check = |args: &[&str]| {
        let mut command = cargo_bin_cmd!("archmonitor");
        let directory = repository.path().join("app/src");
        command.current_dir(directory).args(args).assert()
    };
    check(&["check", "--base", "main"]).success();
    repository.write("app/src/a.py", &function("load", 60));
    check(&["check", "--base", "main"]).code(1);
}

#[test]
fn an_explicit_config_has_an_old_version_too() {
    let repository = Repository::new("");
    repository.write("ci/arch.yaml", &config(10, ""));
    repository.commit_to_main();
    repository.write("ci/arch.yaml", &config(50, ""));
    repository.write("src/a.py", &function("load", 31));
    let args = ["check", "--base", "main", "--config", "ci/arch.yaml"];
    repository
        .run(&args)
        .code(1)
        .stdout(contains("the changed config accepts it"));
}

#[test]
fn a_change_that_adds_the_config_is_judged_by_it() {
    let repository = Repository::empty();
    repository.write("src/a.py", &function("load", 40));
    repository.commit();
    repository.write(CONFIG, &config(10, ""));
    repository
        .check()
        .success()
        .stdout(contains("the base has no config"));
    repository.write("src/b.py", &function("late", 40));
    repository.check().code(1);
}

#[test]
fn an_unknown_base_is_an_error() {
    let repository = Repository::new("");
    repository
        .run(&["check", "--base", "origin/main"])
        .code(2)
        .stderr(contains("does not know the base 'origin/main'; fetch it"));
    repository.git(&["checkout", "-q", "--orphan", "other"]);
    repository.write("src/a.py", "");
    repository.commit();
    repository
        .check()
        .code(2)
        .stderr(contains("fetch the full history"));

    let outside = TempDir::new().unwrap();
    fs::create_dir(outside.path().join("src")).unwrap();
    fs::write(outside.path().join(CONFIG), config(10, "")).unwrap();
    let mut command = cargo_bin_cmd!("archmonitor");
    command.current_dir(outside.path());
    command
        .args(["check", "--base", "main"])
        .assert()
        .code(2)
        .stderr(contains("--base needs a Git repository"));
}

#[test]
fn json_says_how_a_finding_relates_to_the_change() {
    let repository = Repository::new("");
    repository.write("src/a.py", &function("load", 31));
    let json = ["check", "--base", "main", "--format", "json"];
    repository
        .run(&json)
        .code(1)
        .stdout(contains(r#""change": "new""#));
    repository.write(CONFIG, &config(50, ""));
    repository
        .run(&json)
        .code(1)
        .stdout(contains(r#""change": "loosened""#));
}
