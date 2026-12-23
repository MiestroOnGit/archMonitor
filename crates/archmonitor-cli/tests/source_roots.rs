//! Which directories a check walks, and what it says about those it cannot read.

use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

/// Every file gets one finding, so the findings name the checked files.
const RULES: &str = "rules: {max_lines_per_file: 0}\n";

fn tree(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn report(project: &Path) -> Value {
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(project)
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout);
    report.unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)))
}

/// The checked files, sorted.
fn checked(project: &Path) -> Vec<String> {
    let report = report(project);
    let findings = report["findings"].as_array().unwrap().iter();
    let mut files: Vec<String> = findings
        .map(|finding| finding["file"].as_str().unwrap().replace('\\', "/"))
        .collect();
    files.sort();
    files
}

#[test]
fn a_root_beside_the_project_is_walked() {
    let dir = tree(&[
        (
            "app/archmonitor.yaml",
            &format!("roots: [src, ../shared]\n{RULES}"),
        ),
        ("app/src/a.ts", "export const a = 1;\n"),
        ("shared/lib/s.ts", "export const s = 1;\n"),
        ("shared/.gitignore", "gen/\n"),
        ("shared/gen/g.ts", "export const g = 1;\n"),
    ]);
    let files = ["../shared/lib/s.ts", "src/a.ts"];
    assert_eq!(checked(&dir.path().join("app")), files);
    // A repository of the project alone does not hold the other root.
    fs::create_dir(dir.path().join("app/.git")).unwrap();
    assert_eq!(checked(&dir.path().join("app")), files);
    fs::create_dir(dir.path().join(".git")).unwrap();
    assert_eq!(checked(&dir.path().join("app")), files);
}

#[cfg(unix)]
#[test]
fn a_root_that_is_a_link_to_a_directory_is_walked() {
    use std::os::unix::fs::symlink;

    let sources = tree(&[
        ("src/com/A.java", "class A {}\n"),
        ("libs/main/B.java", "class B {}\n"),
        // The directory that a link points to brings its own `.gitignore`.
        ("src/.gitignore", "gen/\n"),
        ("src/gen/G.java", "class G {}\n"),
    ]);
    let dir = tree(&[(
        "archmonitor.yaml",
        &format!("roots: [src, lib/main]\n{RULES}"),
    )]);
    symlink(sources.path().join("src"), dir.path().join("src")).unwrap();
    // A root can also lie below a link.
    symlink(sources.path().join("libs"), dir.path().join("lib")).unwrap();
    // Links inside a root are not followed, so one that leads back up is no loop.
    symlink(sources.path().join("libs"), sources.path().join("src/more")).unwrap();
    symlink(sources.path(), sources.path().join("src/com/up")).unwrap();

    let files = ["lib/main/B.java", "src/com/A.java"];
    assert_eq!(checked(dir.path()), files);
    fs::create_dir(dir.path().join(".git")).unwrap();
    assert_eq!(checked(dir.path()), files);
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_read_gets_a_note() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tree(&[
        ("archmonitor.yaml", &format!("roots: [src]\n{RULES}")),
        ("src/open/a.py", "x = 1\n"),
        ("src/locked/b.py", "x = 1\n"),
        // An excluded directory is not checked anyway, so it needs no note.
        ("src/build/c.py", "x = 1\n"),
        // Neither does one below it, which the walk does not get to.
        ("src/dist/deep/d.py", "x = 1\n"),
    ]);
    let locked = ["src/locked", "src/build", "src/dist/deep"].map(|path| dir.path().join(path));
    let allow = |mode| {
        for path in &locked {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    allow(0o000);
    // Root reads every directory, so it has nothing to report.
    let is_root = fs::read_dir(&locked[0]).is_ok();
    let report = report(dir.path());
    allow(0o755);
    if is_root {
        return;
    }
    assert_eq!(
        report["notes"],
        serde_json::json!([
            "could not read src/locked: permission denied; its files were not checked"
        ])
    );
    assert_eq!(report["files_checked"], 1);
}

#[test]
fn a_check_of_no_source_file_fails_on_warn() {
    let dir = tree(&[
        (
            "archmonitor.yaml",
            "roots: [src]\nrules: {max_lines_per_file: 9}\n",
        ),
        ("src/notes.txt", "no language reads this\n"),
    ]);
    let code = |fail_on: &str| {
        let mut command = cargo_bin_cmd!("archmonitor");
        let check = command.current_dir(dir.path()).arg("check");
        let output = check.args(["--fail-on", fail_on]).output().unwrap();
        output.status.code()
    };
    assert_eq!(code("error"), Some(0));
    assert_eq!(code("never"), Some(0));
    // A check that read nothing is no proof that the code is fine.
    assert_eq!(code("warn"), Some(1));
    fs::write(dir.path().join("src/a.py"), "x = 1\n").unwrap();
    assert_eq!(code("warn"), Some(0));
}
