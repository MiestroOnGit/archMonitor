//! A directory that holds two related languages is one package.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

fn report(files: &[(&str, &str)], config: &str) -> serde_json::Value {
    let dir = TempDir::new().unwrap();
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
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Rule ids and messages of a check with every package rule on.
fn findings(files: &[(&str, &str)]) -> Vec<String> {
    let config = "rules:\n  no_package_cycles: true\n  no_internal_imports: true\n  max_package_fan_out: 0\n  package_dependency_direction: {may_depend_on: {src: []}}\n";
    let report = report(files, config);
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
fn jvm_fixtures_are_test_code_unless_test_paths_overrides_the_defaults() {
    let files = [
        (
            "app/src/testFixtures/java/F.java",
            "package helpers; public class F {}",
        ),
        (
            "app/src/testFixtures/kotlin/K.kt",
            "package helpers\nclass K\n",
        ),
        (
            "app/src/main/java/AppIT.java",
            "package app;\nimport helpers.F;\nimport helpers.K;\nclass AppIT {}",
        ),
    ];
    let config = "rules:\n  no_production_depends_on_test: true\n";
    let first = report(&files, config);
    assert_eq!(first["findings"].as_array().unwrap().len(), 2, "{first}");
    let custom = config.replace(
        "true",
        "{test_paths: ['**/testFixtures/**', '**/*IT.java']}",
    );
    let next = report(&files, &custom);
    assert!(next["findings"].as_array().unwrap().is_empty(), "{next}");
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

/// Lines that a rule against `com.shop.db` reports in `com.shop.api`.
fn forbidden_lines(files: &[(&str, &str)]) -> Vec<u64> {
    let config =
        "rules:\n  forbidden_dependencies: {forbidden: [{from: com.shop.api, to: com.shop.db}]}\n";
    let report = report(files, config);
    let findings = report["findings"].as_array().unwrap().iter();
    findings
        .map(|item| item["line"].as_u64().unwrap())
        .collect()
}

#[test]
fn full_names_cross_between_java_and_kotlin() {
    let kotlin = "package com.shop.api\nclass Api(val db: com.shop.db.Db)\nfun f() = com.shop.db.open()\nval c = com.shop.db.limit\nfun g(shop: Shop) = shop.db.Db\n";
    let found = forbidden_lines(&[
        ("Db.java", "package com.shop.db;\npublic class Db {}\n"),
        (
            "db.kt",
            "package com.shop.db\nfun open() = 1\nval limit = 2\n",
        ),
        ("Api.kt", kotlin),
    ]);
    assert_eq!(found, [2, 3, 4]);

    let found = forbidden_lines(&[
        ("Table.kt", "package com.shop.db\nclass Table\n"),
        (
            "Api.java",
            "package com.shop.api;\nclass Api {\n  com.shop.db.Table table;\n}\n",
        ),
    ]);
    assert_eq!(found, [3]);
}

/// Android view binding generates `databinding` below the package of the app.
/// No file declares it, so an import of it is no edge to the package above.
#[test]
fn an_import_below_a_package_of_the_other_language_is_no_edge_to_it() {
    let from_kotlin = [
        (
            "java/com/acme/shop/App.java",
            "package com.acme.shop;\nimport com.acme.shop.ui.MainActivity;\npublic class App { MainActivity main; }\n",
        ),
        (
            "kotlin/com/acme/shop/ui/MainActivity.kt",
            "package com.acme.shop.ui\nimport com.acme.shop.databinding.ActivityMainBinding\nimport com.acme.shop.sdk.v2.*\nclass MainActivity\n",
        ),
    ];
    let from_java = [
        (
            "kotlin/com/acme/shop/App.kt",
            "package com.acme.shop\nimport com.acme.shop.ui.MainActivity\nclass App(val main: MainActivity)\n",
        ),
        (
            "java/com/acme/shop/ui/MainActivity.java",
            "package com.acme.shop.ui;\nimport com.acme.shop.databinding.ActivityMainBinding;\nimport com.acme.shop.sdk.v2.*;\npublic class MainActivity {}\n",
        ),
    ];
    for files in [from_kotlin, from_java] {
        let report = report(&files, "rules:\n  no_package_cycles: true\n");
        let findings = report["findings"].as_array().unwrap();
        assert!(findings.is_empty(), "{report:#}");
        let unresolved = report["unresolved"].as_array().unwrap().iter();
        let targets: Vec<_> = unresolved
            .map(|item| item["target"].as_str().unwrap())
            .collect();
        assert_eq!(
            targets,
            [
                "com.acme.shop.databinding.ActivityMainBinding",
                "com.acme.shop.sdk.v2.*"
            ]
        );
    }
}

#[test]
fn one_segment_peer_package_needs_a_class_and_not_a_value() {
    let result = report(
        &[
            ("infra/Db.java", "package infra; public class Db {}"),
            (
                "domain/A.kt",
                "package domain\nclass A(val db: infra.Db)\nfun f(infra: Obj) = infra.Db\n",
            ),
        ],
        "rules:\n  forbidden_dependencies: {forbidden: [{from: domain, to: infra}]}\n",
    );
    let findings = result["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{result}");
    assert_eq!(findings[0]["line"], 2);
}

#[test]
fn qualified_library_names_count_directly_and_through_a_helper() {
    let result = report(&[
        ("domain/Use.java", "package domain; import helper.H; class Use { H h; }"),
        ("helper/H.java", "package helper;\npublic class H { vendor.sdk.Client a;\nvoid f(Object vendor) { vendor.sdk.Client.start(); } }"),
        ("domain/C.cs", "namespace domain;\nclass C { global::vendor.sdk.Client c;\nvoid F(object vendor) { vendor.sdk.Client.start(); } }"),
        ("domain/K.kt", "package domain\nclass K(val c: vendor.sdk.Client)\nfun f(vendor: Obj) = vendor.sdk.Client\n"),
        ("domain/J.java", "package domain;\nclass J { vendor.sdk.Client a;\nString s = \"vendor.sdk.Client\";\nvendor.sdk2.Client b; }"),
    ], "rules:\n  forbidden_dependencies: {forbidden: [{from: domain, external: vendor.sdk, indirect: true}]}\n");
    let found = result["findings"].as_array().unwrap();
    assert_eq!(found.len(), 4, "{result}");
    assert_eq!(found.iter().filter(|f| f["line"] == 2).count(), 3);
    assert!(found.iter().any(|f| f["related"][1]["line"] == 2));
    assert!(result["unresolved"].as_array().is_none_or(Vec::is_empty));
}
