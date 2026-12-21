//! Baselines, ignored files, and the flags around them.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const TWO_LINES: &str =
    "version: 1\nroots: [src]\nseverity: error\nrules:\n  max_lines_per_file: 2\n";
const BASELINE: &str = "archmonitor.baseline.json";

struct Project(TempDir);

impl Project {
    fn new(config: &str) -> Self {
        let project = Self(TempDir::new().unwrap());
        fs::create_dir_all(project.0.path().join("src")).unwrap();
        project.write("archmonitor.yaml", config);
        project
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn python(&self, name: &str, lines: usize) {
        self.write(&format!("src/{name}.py"), &"x = 1\n".repeat(lines));
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.0.path().join(relative)).unwrap()
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        self.run_in(".", args)
    }

    fn run_in(&self, dir: &str, args: &[&str]) -> assert_cmd::assert::Assert {
        cargo_bin_cmd!("archmonitor")
            .current_dir(self.0.path().join(dir))
            .args(args)
            .assert()
    }
}

#[test]
fn baseline_accepts_old_findings_and_fails_on_new_ones() {
    let project = Project::new(TWO_LINES);
    project.python("old", 5);
    project.run(&["check"]).code(1);
    project
        .run(&["baseline"])
        .success()
        .stdout(contains("Wrote 1 finding(s)"));
    project.run(&["check"]).success().stdout(contains(
        "0 error(s), 0 warning(s) in 1 file(s), 1 in the baseline",
    ));

    // The measured value may move. A second file is new.
    project.python("old", 6);
    project.run(&["check"]).success();
    project.python("new", 5);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("src/new.py"))
        .stdout(contains("src/old.py").not());
    project
        .run(&["check", "--no-baseline"])
        .code(1)
        .stdout(contains("2 error(s)"));
}

#[test]
fn baseline_accepts_only_the_recorded_number_of_findings() {
    let project = Project::new(
        "roots: [src]\nseverity: error\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: a, to: b}]\n",
    );
    project.write("src/b/m.py", "x = 1\n");
    project.write("src/a/m.py", "import b.m\n");
    project.run(&["baseline"]).success();
    project.write("src/a/m.py", "import b.m\nfrom b import m\n");
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("1 error(s)"));
}

#[test]
fn fixed_findings_are_pointed_out_and_dropped() {
    let project = Project::new(TWO_LINES);
    project.python("old", 5);
    project.run(&["baseline"]).success();
    project.python("old", 1);
    project
        .run(&["check"])
        .success()
        .stdout(contains("1 baseline finding(s) no longer occur"));
    project.run(&["baseline"]).success();
    assert!(project.read(BASELINE).contains("\"findings\": []"));
}

#[test]
fn unreadable_baseline_is_a_tool_error() {
    let project = Project::new(TWO_LINES);
    project.write(BASELINE, "{\"version\": 9, \"findings\": []}");
    project
        .run(&["check"])
        .code(2)
        .stderr(contains("unsupported version 9"));
}

#[test]
fn gitignored_files_are_skipped_unless_turned_off() {
    let project = Project::new(TWO_LINES);
    project.write(".gitignore", "/src/gen/\n");
    project.write("src/gen/big.py", &"x = 1\n".repeat(5));
    project.write("src/.gitignore", "local_*.py\n");
    project.write("src/local_a.py", &"x = 1\n".repeat(5));
    project.python("ok", 1);
    project
        .run(&["check"])
        .success()
        .stdout(contains("in 1 file(s)"));

    project.write(
        "archmonitor.yaml",
        &format!("respect_gitignore: false\n{TWO_LINES}"),
    );
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("2 error(s)"));
}

#[test]
fn fail_on_sets_the_exit_code() {
    let project = Project::new("roots: [src]\nrules:\n  max_lines_per_file: 2\n");
    project.python("a", 5);
    project.run(&["check"]).success();
    project.run(&["check", "--fail-on", "warn"]).code(1);
    project.write("archmonitor.yaml", TWO_LINES);
    project.run(&["check", "--fail-on", "never"]).success();
}

#[test]
fn output_writes_the_report_and_still_prints_text() {
    let project = Project::new(TWO_LINES);
    project.python("a", 5);
    project
        .run(&["check", "--format", "sarif", "--output", "report.sarif"])
        .code(1)
        .stdout(contains("error max_lines_per_file src/a.py"));
    let sarif: serde_json::Value = serde_json::from_str(&project.read("report.sarif")).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
}

#[test]
fn subdirectories_use_the_project_config() {
    let project = Project::new(TWO_LINES);
    project.python("a", 5);
    project
        .run_in("src", &["check"])
        .code(1)
        .stdout(contains("src/a.py"));
    project.run_in("src", &["graph"]).success();

    // A nested repository is its own project.
    fs::create_dir_all(project.0.path().join("other/.git")).unwrap();
    project
        .run_in("other", &["check"])
        .code(2)
        .stderr(contains("no archMonitor config found"));
}

#[test]
fn graph_accepts_an_explicit_config() {
    let project = Project::new(TWO_LINES);
    project.python("a", 1);
    fs::rename(
        project.0.path().join("archmonitor.yaml"),
        project.0.path().join("arch.yaml"),
    )
    .unwrap();
    project
        .run(&["graph", "--config", "arch.yaml"])
        .success()
        .stdout(contains("python:src"));
}
