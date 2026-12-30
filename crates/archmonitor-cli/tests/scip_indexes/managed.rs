//! Use local stand-ins for tools. Tests never install anything on the host.

use super::{index, only_cart, shop, Project, PASSED, RULE, SHOP};
use assert_cmd::cargo::cargo_bin_cmd;
use assert_cmd::Command;
use predicates::str::contains;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const INDEXER: &str = r#"#!/bin/sh
echo called >> "$TEST_ROOT/calls"
echo 'build output'
for arg do last="$arg"; done
/bin/cp "$TEST_ROOT/sample" "$last"
if [ -e "$TEST_ROOT/broken" ]; then echo 'build failed' >&2; exit 4; fi
"#;

impl Project {
    fn managed() -> Self {
        let project = Self::new(RULE);
        project.write("sample", &index("file:///code", &[shop()]));
        project.write("package.json", b"{}");
        project.executable("tools/scip-typescript", INDEXER);
        project
    }

    fn executable(&self, name: &str, script: &str) {
        self.write(name, script.as_bytes());
        let path = self.0.path().join(name);
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, name: &str) -> Command {
        let root = self.0.path();
        let mut cmd = cargo_bin_cmd!("archmonitor");
        cmd.current_dir(root)
            .env("TEST_ROOT", root)
            .env("XDG_CACHE_HOME", self.1.path())
            .env("PATH", root.join("tools"))
            .arg(name);
        cmd
    }

    fn calls(&self) -> usize {
        let path = self.0.path().join("calls");
        fs::read_to_string(path).unwrap_or_default().lines().count()
    }

    fn build_index(&self) -> PathBuf {
        let run = self.command("index").assert().success();
        let line = std::str::from_utf8(&run.get_output().stdout)
            .unwrap()
            .trim();
        let path = PathBuf::from(line.strip_prefix("Wrote ").unwrap());
        assert!(path.is_file());
        path
    }
}

#[test]
fn check_refreshes_after_opt_in_and_baseline_uses_the_same_cache() {
    let project = Project::managed();
    project
        .command("check")
        .assert()
        .success()
        .stdout(contains(PASSED));
    assert_eq!(project.calls(), 0);
    let index = project.build_index();
    assert!(!project.0.path().join("index.scip").exists());
    project
        .command("check")
        .assert()
        .code(1)
        .stdout(only_cart());
    assert_eq!(project.calls(), 1);
    project.write("package-lock.json", b"{}");
    project
        .command("check")
        .arg("--format=json")
        .assert()
        .code(1)
        .stdout(predicates::str::starts_with("{"));
    project.write("src/shop.js", format!("{SHOP}// change\n").as_bytes());
    project
        .command("check")
        .assert()
        .code(1)
        .stdout(only_cart());
    assert_eq!(project.calls(), 3);
    fs::write(index, b"cut off").unwrap();
    project
        .command("baseline")
        .assert()
        .success()
        .stdout(contains("Wrote 1 finding"));
    project.command("check").assert().success();
    assert_eq!(project.calls(), 4);
}

#[test]
fn failed_refresh_never_uses_the_old_index_or_the_partial_output() {
    let project = Project::managed();
    let cached = project.build_index();
    let before = fs::read(&cached).unwrap();
    project.write("broken", b"");
    project.write("tsconfig.json", b"{}");
    project
        .command("check")
        .assert()
        .success()
        .stdout(contains(PASSED))
        .stdout(contains("build failed"));
    assert_eq!(fs::read(cached).unwrap(), before);
    project.write(
        "archmonitor.yaml",
        format!("{RULE}scip: {{mode: required}}\n").as_bytes(),
    );
    project
        .command("check")
        .assert()
        .code(2)
        .stderr(contains("build failed"));
    project.command("baseline").assert().code(2);
    assert!(!project.0.path().join("archmonitor.baseline.json").exists());
}

#[test]
fn neither_off_nor_a_disabled_rule_starts_a_build() {
    let project = Project::managed();
    project.build_index();
    project.write("tsconfig.json", b"{}");
    project.write(
        "archmonitor.yaml",
        format!("{RULE}scip: {{mode: off}}\n").as_bytes(),
    );
    project.command("index").assert().code(2);
    project
        .command("check")
        .assert()
        .success()
        .stdout(contains(PASSED));
    project.write("archmonitor.yaml", b"roots: [src]\nscip: {mode: auto}\n");
    project.command("check").assert().success();
    assert_eq!(project.calls(), 1);
}

#[test]
fn a_failed_first_build_does_not_enable_refresh() {
    let project = Project::managed();
    project.write("sample", b"bad");
    project
        .command("index")
        .assert()
        .code(2)
        .stderr(contains("is no SCIP index"));
    project.command("check").assert().success();
    assert_eq!(project.calls(), 1);
}

#[test]
fn an_unavailable_tool_is_installed_once_outside_the_project() {
    let project = Project::new(RULE);
    project.write("sample", &index("file:///code", &[shop()]));
    project.executable("tools/node", INDEXER);
    project.executable(
        "tools/npm",
        r#"#!/bin/sh
set -eu
test "$PWD" != "$TEST_ROOT"
for arg do last="$arg"; done
echo "$last" >> "$TEST_ROOT/installed"
dir=node_modules/@sourcegraph/scip-typescript/dist/src
/bin/mkdir -p "$dir"
echo 'installed' > "$dir/main.js"
"#,
    );
    project.build_index();
    project.build_index();
    let installed = fs::read_to_string(project.0.path().join("installed")).unwrap();
    assert_eq!(installed, "@sourcegraph/scip-typescript@0.6.2\n");
    assert!(!project.0.path().join("node_modules").exists());
    assert_eq!(project.calls(), 2);
}

#[test]
fn an_incomplete_required_build_neither_opts_in_nor_replaces_a_good_index() {
    let project = Project::managed();
    project.write(
        "archmonitor.yaml",
        format!("{RULE}scip: {{mode: required}}\n").as_bytes(),
    );
    project.write("src/other.js", SHOP.as_bytes());
    project
        .command("index")
        .assert()
        .code(2)
        .stderr(contains("1 of 2"));
    project.command("check").assert().code(2);
    assert_eq!(project.calls(), 1);
    let mut other = shop();
    other.path = "src/other.js".into();
    let both = index("file:///code", &[shop(), other]);
    project.write("sample", &both);
    let path = project.build_index();
    project.write("sample", &index("file:///code", &[shop()]));
    project.command("index").assert().code(2);
    assert_eq!(fs::read(path).unwrap(), both);
    project.command("check").assert().code(1);
    assert_eq!(project.calls(), 3);
}

#[test]
fn a_failed_build_leaves_the_conventional_index_available() {
    let project = Project::managed();
    project.write(
        "archmonitor.yaml",
        format!("{RULE}scip: {{mode: required}}\n").as_bytes(),
    );
    project.write("broken", b"");
    project.write("index.scip", &index("file:///code", &[shop()]));
    project.command("index").assert().code(2);
    project
        .command("check")
        .assert()
        .code(1)
        .stdout(only_cart());
    assert_eq!(project.calls(), 1);
}

#[test]
fn changing_a_shared_typescript_config_triggers_a_refresh() {
    let project = Project::managed();
    project.write("tsconfig.json", br#"{"extends":"./config/base.json"}"#);
    project.write("config/base.json", b"{}");
    project.build_index();
    project.write("config/base.json", br#"{"include":["../src/shop.js"]}"#);
    project.command("check").assert().code(1);
    assert_eq!(project.calls(), 2);
}

#[test]
fn a_source_edit_during_a_build_cannot_poison_the_cache() {
    let project = Project::managed();
    let path = project.build_index();
    let before = fs::read(&path).unwrap();
    let edit = format!("{INDEXER}\necho '// edit' >> src/shop.js\n");
    project.executable("tools/scip-typescript", &edit);
    project.write("sample", &index("file:///different", &[shop()]));
    project.write("package-lock.json", b"{}");
    project
        .command("check")
        .assert()
        .success()
        .stdout(contains("inputs changed while indexing"));
    assert_eq!(fs::read(path).unwrap(), before);
}
