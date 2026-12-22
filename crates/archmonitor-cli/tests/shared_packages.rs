//! A directory that holds two related languages is one package.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// Rule ids and messages of a check with every package rule on.
fn findings(files: &[(&str, &str)]) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = "rules:\n  no_package_cycles: true\n  no_internal_imports: true\n  max_package_fan_out: 0\n  package_dependency_direction: {may_depend_on: {src: []}}\n";
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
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
    let findings = report["findings"].as_array().unwrap();
    let text = |finding: &serde_json::Value, key: &str| finding[key].as_str().unwrap().to_string();
    findings
        .iter()
        .map(|item| format!("{}: {}", text(item, "rule_id"), text(item, "message")))
        .collect()
}

#[test]
fn typescript_and_javascript_in_one_directory_do_not_depend_on_each_other() {
    let found = findings(&[
        ("src/index.js", "export {};\n"),
        (
            "src/a.ts",
            "import { b } from './b.js';\nexport const a = b;\n",
        ),
        (
            "src/b.js",
            "import { c } from './c';\nexport const b = c;\n",
        ),
        ("src/c.ts", "export const c = 1;\n"),
    ]);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_cycle_through_both_languages_is_found() {
    let found = findings(&[
        ("src/ui/view.ts", "import '../store/state.js';\n"),
        ("src/ui/format.js", "export const f = 1;\n"),
        ("src/store/state.js", "import '../ui/format.js';\n"),
    ]);
    let cycles = found.iter().filter(|item| item.contains("package cycle"));
    assert_eq!(cycles.count(), 1, "{found:#?}");
}

#[test]
fn fan_out_counts_a_shared_directory_once() {
    let found = findings(&[
        (
            "src/ui/view.ts",
            "import '../store/a';\nimport '../store/b.js';\n",
        ),
        ("src/store/a.ts", "export {};\n"),
        ("src/store/b.js", "export {};\n"),
    ]);
    let fan_out: Vec<_> = found
        .iter()
        .filter(|item| item.contains("fan_out"))
        .collect();
    assert_eq!(fan_out.len(), 1, "{found:#?}");
    assert!(fan_out[0].contains("depends on 1 other"), "{found:#?}");
}

#[test]
fn java_and_kotlin_share_their_packages() {
    let found = findings(&[
        (
            "a/A.java",
            "package com.a;\nimport com.b.B;\npublic class A { B b; }\n",
        ),
        ("a/K.kt", "package com.a\nclass K\n"),
        (
            "b/B.kt",
            "package com.b\nimport com.a.K\nclass B(val k: K)\n",
        ),
    ]);
    let cycles: Vec<_> = found
        .iter()
        .filter(|item| item.contains("package cycle"))
        .collect();
    assert_eq!(cycles.len(), 1, "{found:#?}");
    assert!(cycles[0].contains("com.a -> com.b -> com.a"), "{cycles:?}");
}

#[test]
fn a_package_with_java_and_kotlin_counts_once_as_a_target() {
    let found = findings(&[
        (
            "a/A.java",
            "package com.a;\nimport com.b.J;\nimport com.b.K;\npublic class A { J j; K k; }\n",
        ),
        ("b/J.java", "package com.b;\npublic class J {}\n"),
        ("b/K.kt", "package com.b\nclass K\n"),
    ]);
    assert!(
        found
            .iter()
            .any(|item| item.contains("com.a depends on 1 other")),
        "{found:#?}"
    );
}
