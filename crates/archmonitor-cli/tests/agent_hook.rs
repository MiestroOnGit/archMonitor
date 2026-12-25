//! `archmonitor agent-hook`, which Claude Code runs before it finishes.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::{contains, diff};
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const RULES: &str = "\
version: 1
roots: [src]
severity: error
rules:
  package_dependency_direction:
    layers: [api, domain, infra]
";

struct Project {
    root: TempDir,
    /// Where the hook remembers what it reported.
    temporary: TempDir,
}

impl Project {
    fn new() -> Self {
        let project = Self {
            root: TempDir::new().unwrap(),
            temporary: TempDir::new().unwrap(),
        };
        project.write("archmonitor.yaml", RULES);
        for file in ["src/api/a.py", "src/domain/a.py", "src/infra/a.py"] {
            project.write(file, "");
        }
        project.git(&["init", "-q", "-b", "main"]);
        project.git(&["add", "-A"]);
        project.git(&["commit", "-q", "-m", "state"]);
        project
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.root.path());
        // A hook that runs the tests must not lend them its repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            command.env_remove(name);
        }
        let output = command.args(identity).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}");
    }

    fn hook(&self, args: &[&str], input: &str) -> Assert {
        self.hook_in(".", args, input)
    }

    fn hook_in(&self, directory: &str, args: &[&str], input: &str) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        let directory = self.root.path().join(directory);
        command.current_dir(directory).arg("agent-hook");
        for name in ["TMPDIR", "TMP", "TEMP"] {
            command.env(name, self.temporary.path());
        }
        command.args(args).write_stdin(input.to_string()).assert()
    }

    /// The agent wants to finish, for the first time in a turn or after the hook.
    fn stop(&self, session: &str, was_sent_back: bool) -> Assert {
        let input =
            format!(r#"{{"session_id": "{session}", "stop_hook_active": {was_sent_back}}}"#);
        self.hook(&["--base", "main"], &input)
    }
}

#[test]
fn an_agent_gets_each_finding_once() {
    let project = Project::new();
    project.stop("one", false).success().stderr(diff(""));

    project.write("src/infra/a.py", "import api.a\n");
    let in_infra = contains("package src/infra may not depend on package src/api");
    let is_told_to_fix = || contains("Fix the code");
    let first = project.stop("one", false).code(2);
    first.stderr(in_infra.clone().and(is_told_to_fix()));
    let again = project.stop("one", true).code(1);
    again.stderr(in_infra.and(is_told_to_fix().not()));
    // The person knows about it, so the next turn does not start over.
    project.stop("one", false).code(1);
    project.stop("two", false).code(2);

    // The attempt to fix it brings another one.
    project.write("src/domain/a.py", "import api.a\n");
    project.stop("one", true).code(2);
    project.stop("one", true).code(1);
}

#[test]
fn a_finding_that_was_fixed_and_comes_back_is_new_in_a_later_turn_only() {
    let project = Project::new();
    let bad = || project.write("src/infra/a.py", "import api.a\n");
    let good = || project.write("src/infra/a.py", "");
    bad();
    project.stop("one", false).code(2);
    good();
    project.stop("one", true).success();
    // Going back and forth in one turn has an end.
    bad();
    project.stop("one", true).code(1);
    good();
    project.stop("one", false).success();
    bad();
    project.stop("one", false).code(2);
    // It counts as fixed also when the agent did that after the hook sent it back.
    good();
    project.stop("one", true).success();
    bad();
    project.stop("one", false).code(2);
}

#[test]
fn a_second_finding_like_a_known_one_is_new() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    project.stop("one", true).code(1);
    project.write("src/infra/a.py", "import api.a\nimport api.a as b\n");
    project.stop("one", false).code(2);
}

#[test]
fn the_agent_gets_only_the_new_findings() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    project.write("src/domain/a.py", "import api.a\n");
    let shown = contains("src/domain/a.py")
        .and(contains("src/infra/a.py").not())
        .and(contains("1 error(s) that you got before are still there"));
    project.stop("one", true).code(2).stderr(shown);
}

#[test]
fn without_a_memory_the_mark_of_claude_code_ends_the_loop() {
    let mut project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    // As in a container that starts anew for each run.
    project.temporary = TempDir::new().unwrap();
    project.stop("one", true).code(1);
}

#[test]
fn projects_in_one_session_are_remembered_apart() {
    let first = Project::new();
    let second = Project::new();
    first.write("src/infra/a.py", "import api.a\n");
    let stop = |project: &Project, was_sent_back: bool| {
        let input = format!(r#"{{"session_id": "one", "stop_hook_active": {was_sent_back}}}"#);
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(project.root.path());
        for name in ["TMPDIR", "TMP", "TEMP"] {
            command.env(name, second.temporary.path());
        }
        command.args(["agent-hook", "--base", "main"]);
        command.write_stdin(input).assert()
    };
    stop(&first, false).code(2);
    stop(&second, false).success();
    stop(&first, true).code(1);
    stop(&second, true).success();
    stop(&first, false).code(1);
}

#[test]
fn an_agent_may_change_its_directory() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    project.write("src/domain/a.py", "import api.a\n");
    for (was_sent_back, code) in [(true, 2), (true, 1), (false, 1)] {
        let input = format!(r#"{{"session_id": "one", "stop_hook_active": {was_sent_back}}}"#);
        project
            .hook_in("src", &["--base", "main"], &input)
            .code(code);
    }
}

#[test]
fn a_finding_fixed_while_the_check_cannot_run_is_new_when_it_comes_back() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    project.write("archmonitor.yaml", "version: 1\nrulez: {}\n");
    project.stop("one", true).code(1);
    project.write("archmonitor.yaml", RULES);
    project.stop("one", false).code(2);
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_the_memory_leads_nowhere() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    project.stop("one", false).code(2);
    let entry = fs::read_dir(project.temporary.path()).unwrap().next();
    let memory = entry.unwrap().unwrap().path();
    fs::remove_file(&memory).unwrap();
    let other = project.root.path().join("other.txt");
    fs::write(&other, "mine").unwrap();
    std::os::unix::fs::symlink(&other, &memory).unwrap();
    project.stop("one", false).code(2);
    assert_eq!(fs::read_to_string(other).unwrap(), "mine");
}

#[test]
fn without_a_session_the_mark_of_claude_code_ends_the_loop() {
    let project = Project::new();
    project.write("src/infra/a.py", "import api.a\n");
    let hook = |input: &str| project.hook(&["--base", "main"], input);
    for input in ["", "no json", "{}", r#"{"stop_hook_active": false}"#] {
        hook(input).code(2);
    }
    hook(r#"{"stop_hook_active": true}"#).code(1);
    let odd_name = r#"{"session_id": "../x", "stop_hook_active": true}"#;
    hook(odd_name).code(1);
}

#[test]
fn a_check_that_cannot_run_does_not_keep_the_agent_busy() {
    let project = Project::new();
    project
        .hook(&[], "{}")
        .code(1)
        .stderr(contains("does not know the base"));
    project
        .hook(&["--bse", "main"], "{}")
        .code(1)
        .stderr(contains("--bse"));
}
