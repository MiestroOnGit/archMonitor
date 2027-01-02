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
fn type_cycles_follow_declared_owners_across_jvm_languages_and_inside_a_csharp_file() {
    for (a, b) in [
        (
            ("A.java", "package p;\nclass A { B b; }"),
            ("B.kt", "package p\nclass B(val a: A)"),
        ),
        (
            ("A.java", "package p;\nclass A { B b; }"),
            ("B.java", "package p; class B { A a; }"),
        ),
        (
            ("A.kt", "package p\nclass A(val b: B)"),
            (
                "B.kt",
                "package p\ntypealias Owner = A\nclass B(val a: Owner)",
            ),
        ),
        (
            ("A.cs", "namespace p;\npartial class A { B b; }"),
            ("B.cs", "namespace p; partial class A {} class B { A? a; }"),
        ),
    ] {
        let rules = "no_package_cycles: true\n  no_type_cycles: {skip_type_imports: true}";
        let report = check(rules, &[a, b], 1);
        let items = report["findings"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["rule_id"], "no_type_cycles");
        assert_eq!(items[0]["related"].as_array().unwrap().len(), 2);
        assert!(
            items[0]["message"]
                .as_str()
                .unwrap()
                .contains("p.A -> p.B -> p.A"),
            "{report}"
        );
        check(rules, &[a, (b.0, "")], 0);
    }
}

#[test]
fn type_cycles_use_one_shortest_chain_and_preserve_other_routes_on_suppression() {
    let a = ("A.cs", "namespace p;\nclass A { B b; C c; }");
    let b = ("B.cs", "namespace p; class B { C c; }");
    let c = ("C.cs", "namespace p; class C { A a; }");
    let rules = "no_type_cycles: true";
    let report = check(rules, &[a, b, c], 1);
    assert_eq!(
        report["findings"][0]["message"],
        "type cycle: p.A -> p.C -> p.A"
    );
    assert_eq!(report["findings"][0]["line"], 2);
    let suppressed = (
        "A.cs",
        "namespace p; class A { B b;\n// archmonitor:ignore no_type_cycles -- temporary\nC c;\n}",
    );
    let report = check(rules, &[suppressed, b, c], 1);
    assert_eq!(
        report["findings"][0]["message"],
        "type cycle: p.A -> p.B -> p.C -> p.A"
    );
}

#[test]
fn type_cycles_require_production_uses_and_unambiguous_targets() {
    let a = ("A.java", "package p; class A { B b; }");
    let b = ("B.java", "package p; class B { A a; }");
    let rules = "no_type_cycles: true";
    check(rules, &[a, ("src/test/java/B.java", b.1)], 0);
    check(
        rules,
        &[a, ("B.java", "package p; import p.A; class B { B b; }")],
        0,
    );
    check(rules, &[a, ("B.java", "package p; class B<A> { A a; }")], 0);
    check("no_type_cycles: {exclude: [B.java]}", &[a, b], 0);
    let report = check(rules, &[a, b, ("other/B.java", "package p; class B {}")], 0);
    assert!(
        report.to_string().contains("ambiguous type reference"),
        "{report}"
    );
}

#[test]
fn base_classes_may_not_use_direct_or_indirect_descendants() {
    let rule = "no_base_uses_derived: true";
    let classes = (
        "Types.cs",
        "namespace Demo;\nclass Middle : Base {}\nclass Leaf : Middle { public static int Count; }",
    );
    let base = ("Base.cs","namespace Demo;\nabstract class Base {\nMiddle Make() => new Middle();\nint Size() => Leaf.Count;\n}");
    let report = check(rule, &[base, classes], 1);
    let items = report["findings"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{report}");
    assert_eq!(items[0]["rule_id"], "no_base_uses_derived");
    assert_eq!(items[0]["file"], "Base.cs");
    assert_eq!(items[0]["line"], 3);
    assert_eq!(items[0]["related"].as_array().unwrap().len(), 1);
    assert_eq!(items[1]["related"].as_array().unwrap().len(), 2);
    check(rule, &[("Base.cs","namespace Demo; abstract class Base { int Size(Box Leaf) => Leaf.Count; } class Box { public int Count; }"),classes],0);
    check(rule, &[("src/test/Base.cs", base.1), classes], 0);
    check(
        "no_base_uses_derived: {exclude: [Base.cs]}",
        &[base, classes],
        0,
    );
    check(
        rule,
        &[(
            "I.cs",
            "interface I { Impl Make(); } class Impl : I { public Impl Make() => this; }",
        )],
        0,
    );
}
