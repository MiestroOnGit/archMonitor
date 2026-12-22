//! Which `.gitignore` files take part.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// Number of files that a check in `project` reads. `project` holds a config and
/// three Python files: `a.py`, `gen/b.py`, and `lib/c.py`.
fn checked_files(project: &str, repositories: &[&str], ignores: &[(&str, &str)]) -> u64 {
    let dir = TempDir::new().unwrap();
    let project = dir.path().join(project);
    for file in ["a.py", "gen/b.py", "lib/c.py"] {
        let path = project.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x = 1\n").unwrap();
    }
    fs::write(project.join("archmonitor.yaml"), "roots: []\n").unwrap();
    for repository in repositories {
        fs::create_dir_all(dir.path().join(repository).join(".git")).unwrap();
    }
    for (path, contents) in ignores {
        fs::write(dir.path().join(path), contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(&project)
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    report["files_checked"].as_u64().unwrap()
}

#[test]
fn files_above_the_repository_do_not_apply() {
    assert_eq!(
        checked_files("home/app", &["home/app"], &[("home/.gitignore", "*\n")]),
        3
    );
    let nested = checked_files(
        "app",
        &["app", "app/lib"],
        &[("app/.gitignore", "c.py\ngen/\n")],
    );
    assert_eq!(nested, 2, "a nested repository has its own rules");
}

#[test]
fn files_between_the_repository_and_the_project_apply() {
    assert_eq!(
        checked_files("mono/app", &["mono"], &[("mono/.gitignore", "gen/\n")]),
        2
    );
}

#[test]
fn without_a_repository_only_the_project_counts() {
    assert_eq!(
        checked_files("home/app", &[], &[("home/.gitignore", "*\n")]),
        3
    );
    assert_eq!(
        checked_files("app", &[], &[("app/.gitignore", "gen/\n")]),
        2
    );
}
