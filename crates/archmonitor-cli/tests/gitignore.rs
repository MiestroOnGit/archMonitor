//! Which `.gitignore` files take part, and what their patterns mean.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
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

/// What Git prints. The commands of a hook get variables that name its repository.
fn git(directory: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    let settings = ["user.name=t", "user.email=t@example.com"];
    let settings = settings.iter().flat_map(|setting| ["-c", setting]);
    // The ignore file of whoever runs the test does not count.
    let settings = settings.chain(["-c", "core.excludesFile=none"]);
    command.current_dir(directory).args(settings).args(args);
    let output = command.output().unwrap();
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?}: {message}");
    String::from_utf8(output.stdout).unwrap()
}

/// A repository with a limit of one line for each file.
fn repository(files: &[&str]) -> TempDir {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let config = "roots: [src]\nseverity: error\nrules:\n  max_lines_per_file: 1\n";
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for file in files {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x = 1\nx = 2\n").unwrap();
    }
    dir
}

#[test]
fn a_pattern_with_braces_hides_no_file_that_git_tracks() {
    let dir = repository(&[]);
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/ok.py"), "x = 1\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "state"]);
    git(dir.path(), &["checkout", "-q", "-b", "change"]);
    fs::write(dir.path().join("src/a.py"), "x = 1\nx = 2\n").unwrap();
    fs::write(dir.path().join(".gitignore"), "src/{a,b}.py\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "change"]);
    assert_eq!(git(dir.path(), &["ls-files", "src/a.py"]), "src/a.py\n");

    let run = |args: &[&str]| {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(dir.path()).args(args).assert()
    };
    for args in [&["check"][..], &["check", "--base", "main"]] {
        run(args).code(1).stdout(contains("file src/a.py has 2"));
    }
    run(&["rules", "--active", "src/a.py"]).success();
}

#[cfg(unix)]
#[test]
fn a_link_is_no_gitignore() {
    let dir = repository(&["src/a.py"]);
    fs::write(dir.path().join("names"), "*.py\n").unwrap();
    std::os::unix::fs::symlink("names", dir.path().join(".gitignore")).unwrap();
    let args = ["ls-files", "--others", "--exclude-standard", "src"];
    assert_eq!(git(dir.path(), &args), "src/a.py\n");
    let mut command = cargo_bin_cmd!("archmonitor");
    let check = command.current_dir(dir.path()).arg("check").assert();
    check.code(1).stdout(contains("file src/a.py has 2"));
}

#[test]
fn patterns_mean_what_they_mean_to_git() {
    let dir = repository(&[
        "src/a.py",
        "src/b.py",
        "src/ab.py",
        "src/[a.py",
        "src/{a,b}.py",
        "src/d/a.py",
        "src/d/e/a.py",
    ]);
    for ignore in [
        "{a,b}.py",
        "src/{a,b}.py",
        "src/{a.py",
        "\\{a,b\\}.py",
        // Git reads a line that a glob library rejects.
        "*.py\n!{a,b.py\n!{a,b}.py",
        "*.py\n![b-ab].py",
        "[a.py",
        "src/[*",
        "[]a].py",
        "*.py\n![\\]a].py",
        "[!a].py",
        "src[!x]a.py",
        "[[:alpha:]].py",
        "[[:letter:]a].py",
        "?.py",
        "a*.py",
        "src/*/a.py",
        "src/**/a.py",
        "src/**",
        "src/d/**",
        "**/d",
        "**\\/a.py",
        "a**.py",
        "/a.py",
        "/src/a.py",
        "d/",
        "d\\/",
        "a.py/",
        "src/*\n!src/d/\n!src/b.py",
        "d/\n!d/a.py",
        "!a.py",
        "#a.py",
        "a.py  ",
        "a.py\\ ",
        "a.py\r",
        "*.py\n!a.py\0",
        "\u{feff}a.py",
    ] {
        fs::write(dir.path().join(".gitignore"), format!("{ignore}\n")).unwrap();
        let args = ["ls-files", "-z", "--others", "--exclude-standard", "src"];
        let kept = git(dir.path(), &args);
        let kept: BTreeSet<&str> = kept.split_terminator('\0').collect();

        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(dir.path());
        let output = command.args(["check", "--format", "json"]).output();
        let report: serde_json::Value = serde_json::from_slice(&output.unwrap().stdout).unwrap();
        let findings = report["findings"].as_array().unwrap().iter();
        let checked: BTreeSet<&str> = findings.map(|it| it["file"].as_str().unwrap()).collect();
        assert_eq!(checked, kept, ".gitignore: {ignore:?}");
    }
}
