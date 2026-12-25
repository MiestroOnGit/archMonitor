//! `archmonitor agent-setup`, which writes files for coding agents.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

struct Project(TempDir);

impl Project {
    fn new() -> Self {
        let project = Self(TempDir::new().unwrap());
        project.write("archmonitor.yaml", "version: 1\n");
        project
    }

    fn write(&self, relative: &str, contents: &str) {
        fs::write(self.0.path().join(relative), contents).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.0.path().join(relative)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path()).args(args).assert()
    }
}

#[test]
fn setup_writes_its_own_section_only() {
    let project = Project::new();
    project
        .run(&["agent-setup"])
        .success()
        .stdout(contains("Wrote"));
    let section = project.read("AGENTS.md");
    assert!(section.contains("archmonitor check --base origin/main"));
    assert!(section.contains("the rules in `archmonitor.yaml`"));

    project.write("AGENTS.md", "# Mine\n\nText.\n");
    project.run(&["agent-setup"]).success();
    let added = project.read("AGENTS.md");
    assert_eq!(added, format!("# Mine\n\nText.\n\n{section}"));

    project.write("AGENTS.md", &format!("{added}\nMore.\n"));
    let setup = ["agent-setup", "--base", "origin/dev"];
    project.run(&setup).success();
    let changed = section.replace("origin/main", "origin/dev");
    let expected = format!("# Mine\n\nText.\n\n{changed}\nMore.\n");
    assert_eq!(project.read("AGENTS.md"), expected);

    project.write("AGENTS.md", "<!-- archmonitor:start -->\n");
    project.run(&["agent-setup"]).code(2);
    project.run(&["agent-setup", "--base", "main; ls"]).code(2);
}

#[test]
fn setup_points_out_a_claude_file_that_hides_the_section() {
    let project = Project::new();
    project.write("CLAUDE.md", "Hello.\n");
    let hint = contains("Add the line `@AGENTS.md`");
    project.run(&["agent-setup"]).success().stdout(hint);
    project.write("CLAUDE.md", "@AGENTS.md\n");
    let hint = contains("CLAUDE.md").not();
    project.run(&["agent-setup"]).success().stdout(hint);
}

#[test]
fn a_hook_with_a_longer_base_is_another_hook() {
    let project = Project::new();
    let setup = |base| project.run(&["agent-setup", "--claude-hook", "--base", base]);
    setup("origin/main-2").success();
    setup("origin/main")
        .success()
        .stdout(contains("Add this hook to it"));
}

#[test]
fn setup_writes_the_hook_but_leaves_other_settings_alone() {
    let project = Project::new();
    let setup = ["agent-setup", "--claude-hook"];
    project.run(&["agent-setup"]).success();
    assert!(!project.0.path().join(".claude").exists());
    project.run(&setup).success();
    let settings: Value = serde_json::from_str(&project.read(".claude/settings.json")).unwrap();
    assert_eq!(
        settings["hooks"]["Stop"][0]["hooks"][0]["command"],
        "archmonitor agent-hook --base origin/main"
    );
    project
        .run(&setup)
        .success()
        .stdout(contains("settings").not());

    project.write(".claude/settings.json", "{}\n");
    project
        .run(&setup)
        .success()
        .stdout(contains("Add this hook to it"));
    assert_eq!(project.read(".claude/settings.json"), "{}\n");
}
