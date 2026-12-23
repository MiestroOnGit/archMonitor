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

/// The text report of a check.
fn text(dir: &TempDir, args: &[&str]) -> String {
    let mut command = cargo_bin_cmd!("archmonitor");
    let output = command.current_dir(dir.path()).arg("check").args(args);
    String::from_utf8(output.output().unwrap().stdout).unwrap()
}

/// One checked file, and four excluded ones: two by the defaults, one by
/// `more.exclude`, and one by a nested config.
const HIDDEN: [(&str, &str); 8] = [
    ("src/a.py", "x = 1\n"),
    ("build/lib/b.py", "x = 1\n"),
    ("src/dist/c.py", "x = 1\n"),
    ("build/notes.txt", "not a source file\n"),
    ("more.exclude", "legacy\n"),
    ("legacy/d.py", "x = 1\n"),
    ("src/api/archmonitor.yaml", "exclude: [gen]\n"),
    ("src/api/gen/e.py", "x = 1\n"),
];

#[test]
fn the_report_counts_excluded_source_files() {
    let dir = project("exclude_from: more.exclude\n", &HIDDEN);
    let found = report(&dir);
    assert_eq!(found["files_checked"], 1);
    assert_eq!(found["files_excluded"], 4);

    // A file that `.gitignore` names is not there for `exclude` to hide.
    fs::write(dir.path().join(".gitignore"), "build/\n").unwrap();
    assert_eq!(report(&dir)["files_excluded"], 3);

    let dir = project("exclude: []\n", &[("src/a.py", "x = 1\n")]);
    assert_eq!(report(&dir)["files_excluded"], 0);
}

#[test]
fn the_default_excludes_get_a_note_when_they_hide_sources() {
    let note = "source file(s) matched the default excludes and were not checked; list them with --verbose";
    let dir = project("exclude_from: more.exclude\n", &HIDDEN);
    let short = text(&dir, &[]);
    assert!(short.contains(&format!("note 2 {note}\n")), "{short}");
    assert!(!short.contains("excluded_file"), "{short}");

    let verbose = text(&dir, &["--verbose"]);
    let listed: Vec<&str> = verbose
        .lines()
        .filter_map(|line| line.strip_prefix("note excluded_file "))
        .collect();
    let hidden = [
        "build/lib/b.py",
        "legacy/d.py",
        "src/api/gen/e.py",
        "src/dist/c.py",
    ];
    assert_eq!(listed, hidden, "{verbose}");
    assert!(!verbose.contains(note), "{verbose}");

    // A list in the config is a choice, so it needs no note.
    let dir = project("exclude: [build, dist, legacy]\n", &HIDDEN);
    let short = text(&dir, &[]);
    assert!(!short.contains("exclude"), "{short}");
    assert_eq!(report(&dir)["files_excluded"], 4);

    // Neither do defaults that hide nothing.
    let dir = project("", &[("src/a.py", "x = 1\n"), ("build/notes.txt", "")]);
    let short = text(&dir, &[]);
    assert!(!short.contains("exclude"), "{short}");
}
