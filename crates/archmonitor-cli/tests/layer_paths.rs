//! Which packages a layer covers when it is written as a path.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// `src/domain` imports `src/api` and `src/api/handlers`, and `src/domain/model`
/// imports `src/api/handlers`.
const FILES: &[(&str, &str)] = &[
    ("src/api/a.ts", "export const a = 1;\n"),
    ("src/api/handlers/h.ts", "export const h = 1;\n"),
    (
        "src/domain/d.ts",
        "import { a } from '../api/a';\nimport { h } from '../api/handlers/h';\nexport const d = [a, h];\n",
    ),
    (
        "src/domain/model/m.ts",
        "import { h } from '../../api/handlers/h';\nexport const m = h;\n",
    ),
];

const DOMAIN_TO_API: &str = "src/domain -> src/api";
const DOMAIN_TO_HANDLERS: &str = "src/domain -> src/api/handlers";
const MODEL_TO_HANDLERS: &str = "src/domain/model -> src/api/handlers";

/// The dependencies that `package_dependency_direction` reports with these
/// settings, and the notes of the check.
fn check(settings: &str) -> (Vec<String>, Vec<String>) {
    let dir = TempDir::new().unwrap();
    let config = format!("rules: {{package_dependency_direction: {{{settings}}}}}\n");
    for (path, contents) in FILES.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let texts = |key: &str, field: Option<&str>| -> Vec<String> {
        let items = report[key].as_array().unwrap().iter();
        let texts = items.map(|item| field.map_or(item, |field| &item[field]));
        texts
            .map(|text| text.as_str().unwrap().to_string())
            .collect()
    };
    let pair = |message: &String| {
        let pair = message.strip_prefix("package ").unwrap();
        pair.replace(" may not depend on package ", " -> ")
    };
    let mut found: Vec<String> = texts("findings", Some("message"))
        .iter()
        .map(pair)
        .collect();
    found.sort();
    (found, texts("notes", None))
}

fn reported(settings: &str) -> Vec<String> {
    let (found, notes) = check(settings);
    assert_eq!(notes, [""; 0], "{settings}");
    found
}

#[test]
fn a_layer_path_covers_the_packages_below_it() {
    let all = [DOMAIN_TO_API, DOMAIN_TO_HANDLERS, MODEL_TO_HANDLERS];
    assert_eq!(reported("layers: [src/api, src/domain]"), all);
    assert_eq!(reported("layers: [api, domain]"), all, "as a name does");
    assert_eq!(reported("layers: [src/domain, src/api]"), [""; 0]);
}

#[test]
fn the_longest_layer_path_wins() {
    // The handlers are the top layer, and the rest of `src/api` is the bottom one.
    assert_eq!(
        reported("layers: [src/api/handlers, src/domain, src/api]"),
        [DOMAIN_TO_HANDLERS, MODEL_TO_HANDLERS]
    );
}

#[test]
fn may_depend_on_reads_paths_as_layers_do() {
    assert_eq!(
        reported("may_depend_on: {src/domain: [], src/api: [src/domain]}"),
        [DOMAIN_TO_API, DOMAIN_TO_HANDLERS, MODEL_TO_HANDLERS],
        "a key covers the packages below it"
    );
    assert_eq!(
        reported("may_depend_on: {src/domain: [src/api]}"),
        [""; 0],
        "and so does a target"
    );
    assert_eq!(
        reported("may_depend_on: {src/domain: [src/api/handlers]}"),
        [DOMAIN_TO_API]
    );
}

#[test]
fn a_layer_path_that_covers_nothing_gets_a_note() {
    let (found, notes) = check("layers: [src/api, src/dom, src/domain/*]");
    assert_eq!(found, [""; 0]);
    let note =
        |layer: &str| format!("'{layer}' in rules.package_dependency_direction matches no package");
    assert_eq!(notes, [note("src/dom"), note("src/domain/*")]);
}
