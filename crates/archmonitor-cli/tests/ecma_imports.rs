use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn check(config: &str, files: &[(&str, &str)], status: i32) -> Value {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .assert()
        .code(status);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

#[test]
fn type_comments_participate_in_dependency_checks() {
    let source = r#"/// <reference path="../api/types.ts" />
/** @import {Order} from "../api/types" */
/**
 * @type {import('../api/types').Order}
 */
const x = {};
/// <reference path="../api/ignored.ts" />
// @import {Order} from '../api/ignored'
/** Try import('../api/ignored') here. */
const sample = "/** @import {Order} from '../api/ignored' */";
"#;
    let files = [
        ("app/main.js", source),
        (
            "api/types.ts",
            "import '../app/main'; export type Order = {};",
        ),
        ("api/ignored.ts", "export {};"),
    ];
    let config =
        "severity: error\nrules:\n  forbidden_dependencies: {forbidden: [{from: app, to: api}]}";
    let report = check(config, &files, 1);
    let lines: Vec<_> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [1, 2, 4]);
    check(
        "severity: error\nrules: {no_package_cycles: true}",
        &files,
        1,
    );
    check(
        "severity: error\nrules: {no_package_cycles: {skip_type_imports: true}}",
        &files,
        0,
    );
}

#[test]
fn a_reference_path_is_relative_even_without_dot_slash() {
    let report = check(
        "severity: error\nrules: {no_package_cycles: true}",
        &[
            (
                "main.ts",
                "/// <reference path='lib/types.ts' />\nexport {};",
            ),
            ("lib/types.ts", "import '../main';"),
        ],
        1,
    );
    assert_eq!(report["findings"][0]["rule_id"], "no_package_cycles");
}
