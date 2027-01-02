use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn check(rules: &str, files: &[(&str, &str)], code: i32) -> Value {
    let dir = TempDir::new().unwrap();
    let config = format!("severity: error\nrules:\n  {rules}\n");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let out = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .assert()
        .code(code);
    if code == 2 {
        return Value::Null;
    }
    serde_json::from_slice(&out.get_output().stdout).unwrap()
}

#[test]
fn files_in_the_same_package_can_form_a_cycle() {
    for (a, b) in [
        (("p/a.ts", "import './b'"), ("p/b.ts", "import './a'")),
        (("p/a.ts", "import './b.js'"), ("p/b.js", "import './a'")),
        (("p/a.py", "from . import b"), ("p/b.py", "from . import a")),
        (
            ("p/a.h", "#include \"b.h\"\n"),
            ("p/b.h", "#include \"a.h\"\n"),
        ),
        (
            ("p/a.hpp", "#include \"b.hpp\"\n"),
            ("p/b.hpp", "#include \"a.hpp\"\n"),
        ),
    ] {
        let rules = "no_package_cycles: true\n  no_file_cycles: true";
        let report = check(rules, &[a, b], 1);
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0]["rule_id"], "no_file_cycles");
        assert_eq!(findings[0]["related"].as_array().unwrap().len(), 2);
        check(rules, &[a, (b.0, "")], 0);
    }
}

#[test]
fn ignored_or_erased_imports_do_not_hide_another_route() {
    let a = ("a.ts", "import './b';\nimport './c';");
    let b = (
        "b.ts",
        "// archmonitor:ignore no_file_cycles -- legacy\nimport './a';",
    );
    let c = ("c.ts", "import type { A } from './a';");
    let report = check("no_file_cycles: true", &[a, b, c], 1);
    assert!(report["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("a.ts -> c.ts -> a.ts"));
    check("no_file_cycles: {skip_type_imports: true}", &[a, b, c], 0);
}

#[test]
fn a_test_file_cannot_change_the_target_policy() {
    let files = [
        ("hub/other.test.js", ""),
        ("app/a.ts", "import '../hub/x';"),
        ("hub/x.ts", "export {};"),
    ];
    let hit=check("max_package_fan_in: 8\noverrides:\n  - languages: [typescript]\n    rules: {max_package_fan_in: 0}",&files,1);
    assert_eq!(hit["findings"][0]["file"], "hub/x.ts");
}

#[test]
fn fan_in_counts_distinct_production_packages_against_the_targets_limit() {
    let files = [
        ("app/a.ts", "import '../hub/lib'; import '../hub/lib';"),
        ("app/b.js", "import '../hub/lib';"),
        ("web/w.ts", "import '../hub/lib';"),
        ("tests/t.ts", "import '../hub/lib';"),
        ("hub/helper.ts", "import './lib';"),
        ("hub/lib.ts", "export {};"),
    ];
    let result = check("max_package_fan_in: {max: 1}", &files, 1);
    let hit = &result["findings"][0];
    assert_eq!(hit["package"], "hub");
    assert_eq!(hit["value"], 2);
    assert_eq!(hit["limit"], 1);
    assert_eq!(hit["related"].as_array().unwrap().len(), 2);
    check("max_package_fan_in: 2", &files, 0);
    check(
        "max_package_fan_in: {max: 1, exclude: ['web/**']}",
        &files,
        0,
    );
    check("max_package_fan_in: true", &files, 2);
    check("max_package_fan_in: {severity: error}", &files, 2);
    check("max_package_fan_in: false", &files, 0);
}

#[test]
fn missing_project_imports_are_distinct_from_libraries() {
    let files=[("src/app.ts","import './missing';\nimport 'react';\nimport '@lib/missing';\n"),
       ("tsconfig.json",r#"{"compilerOptions":{"paths":{"@lib/*":["./src/lib/*"]}}}"#),
       ("src/lib/api.ts","export {};"),
       ("src/a.c","#include <stdio.h>\n#include \"missing.h\"\n#include <shop/missing.h>\n"),
       ("src/X.java","package com.shop;\nimport com.other.Lib;\nimport com.shop.db.Db;\nimport com.shopper.App;\nclass X {}"),
       ("src/test/y.ts","import './unused';")];
    let report = check(
        "no_unresolved_project_imports: {project_prefixes: [com.shop, shop/]}",
        &files,
        1,
    );
    let mut messages = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            item["message"]
                .as_str()
                .unwrap()
                .split_whitespace()
                .last()
                .unwrap()
        })
        .collect::<Vec<_>>();
    messages.sort();
    assert_eq!(
        messages,
        [
            "./missing",
            "@lib/missing",
            "com.shop.db.Db",
            "missing.h",
            "shop/missing.h"
        ]
    );
    check(
        "no_unresolved_project_imports: true",
        &[
            ("a.ts", "import 'react';"),
            ("lib.c", "#include <stdio.h>\n"),
        ],
        0,
    );
    check(
        "no_unresolved_project_imports: {project_prefixes: ['']}",
        &files,
        2,
    );
}

#[test]
fn exhaustive_layers_include_packages_without_imports() {
    let files = [
        ("src/domain/a.ts", "export {};"),
        ("src/tools/b.js", "export {};"),
        ("src/tools/c.ts", "export {};"),
        ("src/tests/d.ts", "export {};"),
    ];
    let rule = "package_dependency_direction: {layers: [domain], exhaustive: true}";
    let report = check(rule, &files, 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert_eq!(report["findings"][0]["package"], "src/tools");
    check(
        "package_dependency_direction: {layers: [domain]}",
        &files,
        0,
    );
    check(
        "package_dependency_direction: {layers: [domain], exhaustive: true, exclude: [src/tools]}",
        &files,
        0,
    );
}

#[test]
fn mixed_language_imports_keep_their_own_origin_policy() {
    let files = [
        ("domain/a.js", "import '../shared/link';"),
        ("domain/b.ts", "import '../api/api';"),
        ("api/api.ts", "export {};"),
        ("shared/link.ts", "import '../api/api';"),
    ];
    let rule="package_dependency_direction: {indirect: true, layers: [domain, api]}\noverrides:\n  - languages: [javascript]\n    rules:\n      package_dependency_direction: {indirect: true, layers: [api, domain]}";
    let hit = check(rule, &files, 1);
    assert_eq!(hit["findings"][0]["file"], "domain/a.js");
}

#[test]
fn an_unlisted_helper_does_not_hide_the_target() {
    let files = [
        ("domain/d.ts", "import '../shared/s';"),
        ("shared/s.ts", "import '../api/a';"),
        ("api/a.ts", "export {};"),
    ];
    let report = check(
        "package_dependency_direction: {layers: [api,domain], indirect: true}",
        &files,
        1,
    );
    let hits = report["findings"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["related"][1]["file"], "shared/s.ts");
    check(
        "package_dependency_direction: {layers: [api,domain]}",
        &files,
        0,
    );
    check(
        "package_dependency_direction: {may_depend_on: {domain: [shared]}, indirect: true}",
        &files,
        1,
    );
    let mut other = files;
    other[1].1 = "export {};";
    check(
        "package_dependency_direction: {layers: [api,domain], indirect: true}",
        &other,
        0,
    );
}

#[test]
fn a_parent_is_not_a_sibling_and_dotted_directories_stay_whole() {
    let files = [
        ("features.a/a.ts", "import '../features.b/b';"),
        ("features.b/b.ts", "export {};"),
    ];
    check("independent_packages: {parents: ['.']}", &files, 1);
    check("independent_packages: {parents: [features]}", &files, 0);
    check(
        "independent_packages: {parents: ['.']}",
        &[("app.ts", "import './features.b/b';"), files[1]],
        0,
    );
}

#[test]
fn every_immediate_child_is_a_slice() {
    let rule = "independent_packages: {parents: [features], shared: [features/kernel]}";
    let mut files = [
        ("features/a/ui/x.ts", "import '../../b/lib';"),
        ("features/a/db.ts", "export {};"),
        ("features/b/lib.ts", "export {};"),
        ("features/kernel/util.ts", "import '../b/lib';"),
    ];
    check(rule, &files, 1);
    files[0].1 = "import '../db'; import '../../kernel/util';";
    check(rule, &files, 0);
    check(
        "independent_packages: {parents: [features], shared: [features/kernel], indirect: true}",
        &files,
        1,
    );
    let java = [
        (
            "A.java",
            "package shop.a; import shop.b.B; class A { B b; }",
        ),
        ("B.java", "package shop.b; public class B {}"),
    ];
    check("independent_packages: {parents: [shop]}", &java, 1);
}

#[test]
fn a_direct_cross_package_include_takes_precedence_in_indirect_mode() {
    let files = [
        (
            "a/pub.h",
            "#include \"../b/pub.h\"\n#include \"../b/impl.h\"\n",
        ),
        ("b/pub.h", "#include \"impl.h\"\n"),
        ("b/impl.h", ""),
    ];
    let hit = check("no_private_header_leaks: {indirect: true}", &files, 1);
    let origin = hit["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["file"] == "a/pub.h")
        .unwrap();
    assert_eq!(origin["line"], 2);
}

#[test]
fn public_headers_cannot_include_their_own_implementation() {
    for (header, target) in [("a.h", "impl.h"), ("a.hpp", "b.cpp"), ("a.h", "b.c")] {
        let include = format!("#include \"{target}\"\n");
        let rules = "no_private_header_leaks: true";
        let report = check(rules, &[(header, &include), (target, "")], 1);
        assert_eq!(report["findings"][0]["file"], header);
        assert_eq!(report["findings"][0]["line"], 1);
        check(rules, &[(header, ""), (target, "")], 0);
    }
}

#[test]
fn include_paths_cross_packages_only_on_request() {
    let files = [
        ("a/pub.h", "#include \"../b/b.h\"\n"),
        ("b/b.h", "#include \"../c/impl.h\"\n"),
        ("c/impl.h", ""),
    ];
    check("no_private_header_leaks: true", &files, 0);
    let report = check("no_private_header_leaks: {indirect: true}", &files, 1);
    assert_eq!(
        report["findings"][0]["related"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn module_units_and_partitions_use_file_edges() {
    let rule = "no_file_cycles: true";
    let api = (
        "api.cppm",
        "export module shop.api;\nexport import :model;\n",
    );
    let part = (
        "model.ixx",
        "export module shop.api:model;\nimport shop.api;\n",
    );
    let report = check(rule, &[api, part], 1);
    let cycle = &report["findings"][0];
    assert_eq!(cycle["line"], 2);
    assert_eq!(cycle["related"].as_array().unwrap().len(), 2);
    check(
        rule,
        &[
            api,
            (
                "model.ixx",
                "export module shop.api:model;\n// import shop.api;\n",
            ),
        ],
        0,
    );
    check(
        rule,
        &[api, part, ("second.cppm", "export module shop.api;\n")],
        0,
    );
}

#[test]
fn kotlin_internal_visibility_distinguishes_declarations_sharing_a_file() {
    let rule = "no_internal_imports: {kotlin_internal: true}";
    let target = (
        "api/Types.kt",
        "package api\ninternal class Secret\nclass Public\ninternal fun hidden() = 1\n",
    );
    for source in [
        (
            "app/Caller.kt",
            "package app\nimport api.Secret as Alias\nclass Caller(val x: Alias)",
        ),
        (
            "app/Caller.java",
            "package app;\nimport api.Secret;\nclass Caller { Secret x; }",
        ),
        (
            "app/Caller.kt",
            "package app\nimport api.hidden\nfun work() = hidden()",
        ),
        (
            "app/Caller.kt",
            "package app\nimport api.*\nclass Caller(val x: Secret)",
        ),
    ] {
        let report = check(rule, &[target, source], 1);
        let items = report["findings"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{report}");
        assert_eq!(items[0]["rule_id"], "no_internal_imports");
        assert_eq!(items[0]["file"], source.0);
        assert_eq!(items[0]["related"][0]["file"], target.0);
        check("no_internal_imports: true", &[target, source], 0);
    }
    check(
        rule,
        &[
            target,
            (
                "app/Caller.kt",
                "package app\nimport api.Public\nclass Caller(val x: Public)",
            ),
        ],
        0,
    );
    check(
        rule,
        &[
            target,
            ("api/Caller.java", "package api; class Caller { Secret x; }"),
        ],
        0,
    );
    check(
        rule,
        &[
            target,
            (
                "app/Caller.kt",
                "package app\nimport api.*\nclass Caller(val x: Public)",
            ),
        ],
        0,
    );
    check(
        rule,
        &[
            target,
            ("api/Other.kt", "package api\nfun hidden(x: Int) = x"),
            (
                "app/Caller.kt",
                "package app\nimport api.hidden\nfun work() = hidden(1)",
            ),
        ],
        0,
    );
}

#[test]
fn an_unknown_condition_cannot_prove_the_target_unreachable() {
    let files = [
        ("main.c", "#if VERSION > 12\n#include \"api.h\"\n#endif\n"),
        ("api.h", "#include \"impl.h\"\n"),
        ("impl.h", "int read();\n"),
    ];
    let report = check("no_unreachable_files: {entry_files: [main.c]}", &files, 0);
    assert!(report.to_string().contains("unsupported expression"));
}
