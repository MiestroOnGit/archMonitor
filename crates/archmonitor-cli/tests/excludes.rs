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

#[test]
fn braces_in_an_exclude_name_each_choice() {
    let files = ["a.py", "gen/b.py", "tmp/c.py"].map(|name| format!("src/{name}"));
    let files = files.each_ref().map(|path| (path.as_str(), "x = 1\n"));
    let dir = project("exclude: [\"src/{gen,tmp}\"]\n", &files);
    assert_eq!(report(&dir)["files_checked"], 1);
}

/// The text report of a check.
fn text(dir: &TempDir, args: &[&str]) -> String {
    let mut command = cargo_bin_cmd!("archmonitor");
    let output = command.current_dir(dir.path()).arg("check").args(args);
    String::from_utf8(output.output().unwrap().stdout).unwrap()
}

/// One checked file. `build` and `src/dist` are left out by the defaults and
/// `legacy` by `more.exclude`, which also names a single file. A nested config
/// names another one.
const HIDDEN: [(&str, &str); 8] = [
    ("src/a.py", "x = 1\n"),
    ("build/lib/b.py", "x = 1\n"),
    ("src/dist/c.py", "x = 1\n"),
    ("more.exclude", "legacy\n**/*.gen.py\n"),
    ("legacy/d.py", "x = 1\n"),
    ("src/model.gen.py", "x = 1\n"),
    ("src/api/archmonitor.yaml", "exclude: [gen]\n"),
    ("src/api/gen/e.py", "x = 1\n"),
];

/// The paths that the verbose report lists as `kind`.
fn listed(dir: &TempDir, kind: &str) -> Vec<String> {
    let prefix = format!("note {kind} ");
    let verbose = text(dir, &["--verbose"]);
    let paths = verbose
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix));
    paths.map(str::to_string).collect()
}

#[test]
fn the_report_counts_excluded_directories_and_source_files() {
    let dir = project("exclude_from: more.exclude\n", &HIDDEN);
    let found = report(&dir);
    assert_eq!(found["files_checked"], 1);
    // The files below an excluded directory are not read, so nothing counts them.
    assert_eq!(found["directories_excluded"], 3);
    assert_eq!(found["files_excluded"], 2);
    let directories = ["build", "legacy", "src/dist"];
    assert_eq!(listed(&dir, "excluded_directory"), directories);
    let files = ["src/api/gen/e.py", "src/model.gen.py"];
    assert_eq!(listed(&dir, "excluded_file"), files);

    // A directory that `.gitignore` names is not there for `exclude` to leave out.
    fs::write(dir.path().join(".gitignore"), "build/\n").unwrap();
    assert_eq!(report(&dir)["directories_excluded"], 2);
    assert_eq!(listed(&dir, "excluded_directory"), ["legacy", "src/dist"]);

    let dir = project("exclude: []\n", &[("src/a.py", "x = 1\n")]);
    let found = report(&dir);
    assert_eq!(found["directories_excluded"], 0);
    assert_eq!(found["files_excluded"], 0);
}

#[test]
fn the_default_excludes_get_a_note_for_what_they_leave_out() {
    let note = |what: &str| {
        format!("note the default excludes left out {what}; list them with --verbose\n")
    };
    let dir = project("exclude_from: more.exclude\n", &HIDDEN);
    let short = text(&dir, &[]);
    assert!(short.contains(&note("2 directories")), "{short}");
    assert!(!short.contains("excluded_"), "{short}");
    let verbose = text(&dir, &["--verbose"]);
    assert!(!verbose.contains("default excludes"), "{verbose}");

    // A root in an excluded directory is walked, and each of its files is left out.
    let files = [
        ("src/a.py", "x = 1\n"),
        ("src/build/b.py", "x = 1\n"),
        ("dist/c.py", "x = 1\n"),
        ("dist/d.py", "x = 1\n"),
    ];
    let dir = project("roots: [src, dist]\n", &files);
    let short = text(&dir, &[]);
    let both = note("1 directory and 2 source file(s)");
    assert!(short.contains(&both), "{short}");
    assert_eq!(listed(&dir, "excluded_directory"), ["src/build"]);
    assert_eq!(listed(&dir, "excluded_file"), ["dist/c.py", "dist/d.py"]);
    let dir = project("roots: [dist]\n", &files);
    let short = text(&dir, &[]);
    assert!(short.contains(&note("2 source file(s)")), "{short}");

    // A list in the config is a choice, so it needs no note.
    let dir = project("exclude: [build, dist, legacy]\n", &HIDDEN);
    let short = text(&dir, &[]);
    assert!(!short.contains("exclude"), "{short}");
    assert_eq!(report(&dir)["directories_excluded"], 3);

    // Neither do defaults that leave nothing out.
    let dir = project("", &[("src/a.py", "x = 1\n")]);
    let short = text(&dir, &[]);
    assert!(!short.contains("exclude"), "{short}");
}
