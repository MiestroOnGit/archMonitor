//! The commands that coding agents use: `allows`, `rules --active`, `agent-setup`,
//! and `agent-hook`.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::{contains, diff};
use serde_json::Value;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const RULES: &str = "\
version: 1
roots: [src]
severity: error
rules:
  max_function_lines: 10
  no_package_cycles: true
  no_internal_imports: true
  package_dependency_direction:
    layers: [api, domain, infra]
  forbidden_dependencies:
    forbidden:
      - { from: domain, external: django }
      - { from: tools, to: infra, indirect: true }
";

struct Project(TempDir);

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let project = Self(TempDir::new().unwrap());
        project.write("archmonitor.yaml", RULES);
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    }

    /// `api` uses `domain`, which uses `infra`.
    fn layered() -> Self {
        Self::new(&[
            ("src/api/a.py", "import domain.a\n"),
            ("src/domain/a.py", "import infra.a\n"),
            ("src/infra/a.py", ""),
            ("src/tools/a.py", ""),
        ])
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.0.path().join(relative)).unwrap()
    }

    fn run_in(&self, directory: &str, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path().join(directory));
        command.args(args).assert()
    }

    fn run(&self, args: &[&str]) -> Assert {
        self.run_in(".", args)
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.0.path()).args(identity).args(args);
        assert!(command.output().unwrap().status.success(), "git {args:?}");
    }
}

#[test]
fn an_allowed_dependency_gets_a_yes() {
    let project = Project::layered();
    for (from, to) in [
        ("api", "infra"),
        ("src/api", "src/infra"),
        ("src/api/a.py", "infra"),
        ("src/api/new.py", "infra"),
        ("api", "domain"),
    ] {
        project
            .run(&["allows", from, to])
            .success()
            .stdout(contains("yes: src/api").and(contains(" may use src/")));
    }
}

#[test]
fn a_layer_rule_says_no() {
    let project = Project::layered();
    project.run(&["allows", "infra", "domain"]).code(1).stdout(
        contains("no: src/infra may not use src/domain\n")
            .and(contains(
                "error package_dependency_direction src/infra/a.py",
            ))
            .and(contains(
                "package src/infra may not depend on package src/domain",
            )),
    );
}

#[test]
fn a_new_cycle_says_no_and_names_no_line_for_the_new_import() {
    let project = Project::new(&[
        ("src/left/a.py", "import right.a\n"),
        ("src/right/a.py", ""),
    ]);
    project.run(&["allows", "right", "left"]).code(1).stdout(
        contains("error no_package_cycles")
            .and(contains("at src/right/a.py src/right depends on src/left"))
            .and(contains("4294967295").not()),
    );
    project.run(&["allows", "left", "right"]).success();
}

#[test]
fn an_import_that_breaks_a_rule_already_is_still_not_allowed() {
    let project = Project::new(&[("src/domain/a.py", "import api.a\n"), ("src/api/a.py", "")]);
    project.run(&["allows", "domain", "api"]).code(1);
}

#[test]
fn a_path_through_other_packages_says_no() {
    let project = Project::layered();
    project
        .run(&["allows", "tools", "domain"])
        .code(1)
        .stdout(contains("forbidden from reaching package src/infra"));
}

#[test]
fn an_internal_package_says_no() {
    let project = Project::new(&[
        ("src/api/a.py", ""),
        ("src/domain/internal/b.py", ""),
        ("src/domain/a.py", ""),
    ]);
    project
        .run(&["allows", "api", "src/domain/internal"])
        .code(1)
        .stdout(contains("no_internal_imports"));
    project
        .run(&["allows", "domain", "src/domain/internal"])
        .success();
}

#[test]
fn libraries_are_asked_about_with_a_flag() {
    let project = Project::layered();
    let ask = |from: &str| project.run(&["allows", from, "--external", "django.db"]);
    ask("api").success();
    ask("domain")
        .code(1)
        .stdout(contains("no: src/domain may not use django.db").and(contains("external django")));
    project.run(&["allows", "domain"]).code(2);
}

#[test]
fn a_package_that_does_not_exist_yet_goes_by_its_path() {
    let project = Project::layered();
    project
        .run(&["allows", "src/domain/orders", "api"])
        .code(1)
        .stdout(contains("no: src/domain/orders may not use src/api"));
    project.run(&["allows", "domain", "src/api/forms"]).code(1);
    project
        .run(&["allows", "domain", "orders"])
        .code(2)
        .stderr(contains("no package or file is called 'orders'").and(contains("src/orders")));
    project
        .run(&["allows", "doma", "api"])
        .code(2)
        .stderr(contains("similar names are src/domain"));
}

#[test]
fn a_name_that_fits_several_packages_is_an_error() {
    let project = Project::new(&[("src/a/api/x.py", ""), ("src/b/api/x.py", "")]);
    project
        .run(&["allows", "api", "src/a"])
        .code(2)
        .stderr(contains("'api' can be src/a/api, src/b/api"));
}

#[test]
fn paths_can_be_relative_to_the_current_directory() {
    let project = Project::layered();
    project
        .run_in("src", &["allows", "infra/a.py", "domain"])
        .code(1)
        .stdout(contains("no: src/infra/a.py may not use src/domain"));
    project
        .run_in("src/infra", &["rules", "--active", "."])
        .success()
        .stdout(contains("src/infra (python)"));
}

#[test]
fn java_packages_go_by_name() {
    let project = Project::new(&[
        ("src/com/x/api/A.java", "package com.x.api;\nclass A {}\n"),
        (
            "src/com/x/domain/B.java",
            "package com.x.domain;\nclass B {}\n",
        ),
    ]);
    for (from, to) in [
        ("com.x.domain", "com.x.api"),
        ("domain", "api"),
        ("src/com/x/domain/B.java", "src/com/x/api/A.java"),
    ] {
        project.run(&["allows", from, to]).code(1).stdout(contains(
            "package com.x.domain may not depend on package com.x.api",
        ));
    }
}

#[test]
fn active_rules_show_what_is_on_and_how() {
    let project = Project::layered();
    let shown = contains("error max_function_lines: 10\n")
        .and(contains(
            "layers, each of which may use itself and those after it: api, domain, infra",
        ))
        .and(contains("domain may not use library django"))
        .and(contains(
            "tools may not use infra, also not through other packages",
        ))
        .and(contains("max_lines_per_file").not());
    project.run(&["rules", "--active"]).success().stdout(shown);
}

#[test]
fn active_rules_of_a_path_follow_overrides_and_nested_configs() {
    let project = Project::layered();
    let overrides =
        "overrides:\n  - paths: [src/api/**]\n    rules:\n      max_function_lines: 25\n";
    project.write("archmonitor.yaml", &format!("{RULES}{overrides}"));
    project.write(
        "src/domain/archmonitor.yaml",
        "version: 1\nrules:\n  no_package_cycles: false\n",
    );
    project
        .run(&["rules", "--active"])
        .success()
        .stdout(contains("Name a path"));
    project
        .run(&["rules", "--active", "src/api/a.py"])
        .success()
        .stdout(contains("max_function_lines: 25"));
    project
        .run(&["rules", "--active", "src/domain/new.py"])
        .success()
        .stdout(contains("max_function_lines: 10").and(contains("no_package_cycles").not()));
    project
        .run(&["rules", "--active", "docs"])
        .code(2)
        .stderr(contains("no source file is in docs"));
    project.run(&["rules", "src/api"]).code(2);
}

#[test]
fn setup_writes_its_own_section_only() {
    let project = Project::layered();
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
    let project = Project::layered();
    project.write("CLAUDE.md", "Hello.\n");
    let hint = contains("Add the line `@AGENTS.md`");
    project.run(&["agent-setup"]).success().stdout(hint);
    project.write("CLAUDE.md", "@AGENTS.md\n");
    let hint = contains("CLAUDE.md").not();
    project.run(&["agent-setup"]).success().stdout(hint);
}

#[test]
fn setup_writes_the_hook_but_leaves_other_settings_alone() {
    let project = Project::layered();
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

#[test]
fn the_hook_sends_an_agent_back_once() {
    let project = Project::layered();
    project.git(&["init", "-q", "-b", "main"]);
    project.git(&["add", "-A"]);
    project.git(&["commit", "-q", "-m", "state"]);
    let hook = |input: &str| {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(project.0.path());
        command.args(["agent-hook", "--base", "main"]);
        command.write_stdin(input.to_string()).assert()
    };
    let (first, second) = (
        r#"{"stop_hook_active": false}"#,
        r#"{"stop_hook_active": true}"#,
    );
    hook(first).success().stderr(diff(""));

    project.write("src/infra/a.py", "import api.a\n");
    let findings = contains("may not depend on package src/api");
    hook(first)
        .code(2)
        .stderr(findings.clone().and(contains("Fix the code")));
    hook(second)
        .code(1)
        .stderr(findings.and(contains("Fix the code").not()));

    // A check that cannot run does not keep the agent busy.
    let mut command = cargo_bin_cmd!("archmonitor");
    command.current_dir(project.0.path());
    command
        .args(["agent-hook"])
        .write_stdin(first)
        .assert()
        .code(1)
        .stderr(contains("does not know the base"));
}
