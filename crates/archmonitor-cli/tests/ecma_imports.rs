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

fn workspace(config: &str, source: &str, status: i32) -> Value {
    check(
        config,
        &[
            ("package.json", r#"{"workspaces":["pkg/*"]}"#),
            ("pkg/client/package.json", r#"{"name":"client"}"#),
            ("pkg/client/app.ts", source),
            (
                "pkg/shop/package.json",
                r#"{"name":"@demo/shop","exports":{".":{"types":"./types/order.ts","require":"./old/order.js","import":"./esm/order.js","default":"./other/order.js"},"./view/*":"./esm/*.js","./view/hidden":null,"./blocked/*":null}}"#,
            ),
            ("pkg/shop/esm/order.js", "export {};"),
            ("pkg/shop/esm/index.js", "export {};"),
            ("pkg/shop/esm/hidden.js", "export {};"),
            ("pkg/shop/old/order.js", "module.exports = {};"),
            ("pkg/shop/types/order.ts", "export type Order = {};"),
            ("pkg/shop/other/order.js", "export {};"),
        ],
        status,
    )
}

#[test]
fn exports_choose_conditions_in_manifest_order_and_block_private_subpaths() {
    let source="import '@demo/shop';\nrequire('@demo/shop');\nimport type {Order} from '@demo/shop';\nimport '@demo/shop/view/order';\n";
    let config = "severity: error\nrules: {no_internal_imports: true}";
    workspace(config, source, 0);
    let private="import '@demo/shop/unknown';\nimport '@demo/shop/view/hidden';\nimport '@demo/shop/blocked/private';\nimport '../shop/esm/hidden.js';";
    let report = workspace(config, private, 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 4);
    for (target, expected) in [
        ("esm", vec![1, 4]),
        ("old", vec![2]),
        ("types", vec![3]),
        ("other", vec![]),
    ] {
        let config=format!("severity: error\nrules:\n  forbidden_dependencies:\n    forbidden: [{{from: client, to: {target}}}]");
        let report = workspace(&config, source, i32::from(!expected.is_empty()));
        let lines: Vec<_> = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["line"].as_u64().unwrap())
            .collect();
        assert_eq!(lines, expected);
    }
}

#[test]
fn production_dependencies_belong_in_the_nearest_manifest() {
    let config = "severity: error\nrules: {no_undeclared_dependencies: true}";
    let manifest = r#"{"name":"web","devDependencies":{"@demo/kit":"1"},"optionalDependencies":{"opt":"1"},"peerDependencies":{"lib":"*"},"dependencies":{"ok":"1"}}"#;
    let report=check(config,&[
        ("package.json",r#"{"dependencies":{"missing":"1"}}"#),
        ("src/package.json",manifest),
        ("src/app.ts","import type {T} from 'types';\nimport 'node:os'; import 'fs/promises'; import 'web/ui'; import 'ok'; import 'opt'; import 'lib';\nimport '@demo/kit/form';\nrequire('missing');"),
        ("src/test/app.js","require('tests');")
    ],1);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["line"], 3);
    assert!(findings[0]["message"]
        .as_str()
        .unwrap()
        .contains("only in devDependencies"));
    assert_eq!(findings[1]["line"], 4);
    check(
        config,
        &[("package.json", manifest), ("src/app.js", "import 'lib';")],
        0,
    );
    workspace(config, "import '@demo/shop/view/order';", 1);
}

#[test]
fn relative_imports_stop_at_the_nearest_package_root() {
    let config = "severity: error\nrules: {no_relative_package_imports: true}";
    let source =
        "import type {Order} from '../shop/types/order';\nrequire('../shop/old/order.js');";
    let report = workspace(config, source, 1);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["line"], 2);
    assert!(findings[0]["message"]
        .as_str()
        .unwrap()
        .contains("pkg/shop/package.json"));
    workspace(config, "import '@demo/shop';", 0);
    check(
        config,
        &[
            ("package.json", "{}"),
            ("app/main.js", "import '../shared/api';"),
            ("shared/api.js", "export {};"),
        ],
        0,
    );
}
