//! Which files `exclude` keeps out of a check, and what the report says about them.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

fn project(config: &str, files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn report(dir: &TempDir) -> serde_json::Value {
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn sources_in_a_bin_directory_are_checked() {
    // Cargo keeps further binaries in `src/bin`, and Node its commands in `bin`.
    let dir = project(
        "roots: [src, bin]\n",
        &[
            ("src/lib.rs", "pub struct A;\n"),
            ("src/bin/tool.rs", "struct B;\nfn main() {}\n"),
            ("bin/cli.js", "console.log(1);\n"),
            ("src/obj/Generated.cs", "class Generated {}\n"),
        ],
    );
    assert_eq!(report(&dir)["files_checked"], 3);
}

#[test]
fn an_empty_exclude_list_turns_the_defaults_off() {
    let files = [("src/a.py", "x = 1\n"), ("build/b.py", "x = 1\n")];
    let checked = |config: &str| report(&project(config, &files))["files_checked"].clone();
    assert_eq!(checked(""), 1);
    assert_eq!(checked("exclude: []\n"), 2);
    // A key whose entries are all commented out counts as not set.
    assert_eq!(checked("exclude:\n#  - gen\n"), 1);
    assert_eq!(checked("exclude: [gen]\n"), 2);
}
