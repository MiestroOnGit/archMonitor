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
