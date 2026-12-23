//! Which dependencies the configured rules allow.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

const JAVA: &[(&str, &str)] = &[
    (
        "src/domain/order/Order.java",
        "package domain.order;\nimport domain.model.M;\nimport api.Api;\npublic class Order { M m; Api a; }\n",
    ),
    ("src/domain/model/M.java", "package domain.model;\npublic class M {}\n"),
    ("src/api/Api.java", "package api;\npublic class Api {}\n"),
];

const RUST: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    ),
    ("src/lib.rs", "mod db;\n"),
    ("src/db.rs", "pub mod api;\n"),
    ("src/db/api.rs", "pub fn a() {}\n"),
];

fn findings(config: &str, files: &[(&str, &str)]) -> Vec<String> {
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
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let findings = report["findings"].as_array().unwrap().iter();
    let message = |item: &serde_json::Value| item["message"].as_str().unwrap().to_string();
    findings.map(message).collect()
}

fn rule(settings: &str, files: &[(&str, &str)]) -> Vec<String> {
    findings(&format!("rules: {{{settings}}}\n"), files)
}

#[test]
fn packages_of_one_may_depend_on_entry_use_each_other() {
    let found = rule(
        "package_dependency_direction: {may_depend_on: {domain: [], api: [domain]}}",
        JAVA,
    );
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0].ends_with("may not depend on package api"),
        "{found:#?}"
    );
    // The longer name is an entry of its own.
    let found = rule(
        "package_dependency_direction: {may_depend_on: {domain: [], domain.model: []}}",
        JAVA,
    );
    assert_eq!(found.len(), 2, "{found:#?}");
}

#[test]
fn a_package_is_not_forbidden_from_itself() {
    let files = [
        ("src/domain/a.ts", "import './b';\nimport '../api/c';\n"),
        ("src/domain/b.ts", "export {};\n"),
        ("src/api/c.ts", "export {};\n"),
    ];
    let found = rule(
        "forbidden_dependencies: {forbidden: [{from: src/domain, to: '**'}]}",
        &files,
    );
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("package src/api"), "{found:#?}");
}

#[test]
fn a_rust_mod_declaration_is_no_dependency() {
    let rules = [
        "package_dependency_direction: {layers: [api, db]}",
        "forbidden_dependencies: {forbidden: [{from: 'demo::db', to: 'demo::db::api'}]}",
    ];
    let uses = [RUST, &[("src/db.rs", "pub mod api;\nuse self::api::a;\n")]].concat();
    for settings in rules {
        assert_eq!(rule(settings, RUST), [""; 0], "{settings}");
        assert_eq!(rule(settings, &uses).len(), 1, "{settings}");
    }
}

#[test]
fn an_empty_list_clears_an_inherited_one() {
    let clears = |settings: &str, cleared: &str| {
        let with = |value: &str| {
            let config = format!(
                "rules: {{{settings}}}\noverrides: [{{paths: ['**'], rules: {{{value}}}}}]\n"
            );
            findings(&config, JAVA).len()
        };
        (with(""), with(cleared))
    };
    let direction = "package_dependency_direction";
    let forbidden = "forbidden_dependencies";
    let pair = "forbidden: [{from: domain, to: api}]";
    for (settings, cleared, expected) in [
        (
            format!("{direction}: {{layers: [api, domain]}}"),
            format!("{direction}: {{layers: []}}"),
            (1, 0),
        ),
        (
            format!("{direction}: {{may_depend_on: {{domain: []}}}}"),
            format!("{direction}: {{may_depend_on: {{}}}}"),
            (1, 0),
        ),
        (
            format!("{forbidden}: {{{pair}}}"),
            format!("{forbidden}: {{forbidden: []}}"),
            (1, 0),
        ),
        (
            format!("{forbidden}: {{{pair}, exclude: ['src/**']}}"),
            format!("{forbidden}: {{exclude: []}}"),
            (0, 1),
        ),
        // A key without a value is not set.
        (
            format!("{direction}: {{layers: [api, domain]}}"),
            format!("{direction}: {{layers: }}"),
            (1, 1),
        ),
        (
            format!("{direction}: {{may_depend_on: {{domain: []}}}}"),
            format!("{direction}: {{may_depend_on: }}"),
            (1, 1),
        ),
    ] {
        assert_eq!(
            clears(&settings, &cleared),
            expected,
            "{settings} / {cleared}"
        );
    }
}

#[test]
fn no_internal_names_leave_every_package_open() {
    let files = [
        ("src/a/a.ts", "import '../b/internal/x';\n"),
        ("src/b/internal/x.ts", "export {};\n"),
    ];
    let check = |names: &str| {
        let config = format!(
            "rules: {{no_internal_imports: true}}\nencapsulation: {{internal_names: {names}}}\n"
        );
        findings(&config, &files).len()
    };
    assert_eq!((check("[]"), check("[internal]")), (0, 1));
}

/// The number of internal imports by default, and with `allow_parent: false`.
fn internal_imports(files: &[(&str, &str)]) -> (usize, usize) {
    let default = rule("no_internal_imports: true", files);
    let closed = rule("no_internal_imports: {allow_parent: false}", files);
    (default.len(), closed.len())
}

#[test]
fn a_package_may_use_its_own_internal_package() {
    let java = [
        (
            "src/api/Api.java",
            "package api;\nimport api.internal.A;\npublic class Api { A a; }\n",
        ),
        (
            "src/api/internal/A.java",
            "package api.internal;\npublic class A {}\n",
        ),
    ];
    let csharp = [
        (
            "src/Shop/Api.cs",
            "namespace Acme.Shop;\nclass Api { Acme.Shop.internal.A a; }\n",
        ),
        (
            "src/Shop/internal/A.cs",
            "namespace Acme.Shop.internal;\npublic class A {}\n",
        ),
    ];
    let kotlin = [
        (
            "src/api/Api.kt",
            "package api\nimport api.internal.A\nclass Api(val a: A)\n",
        ),
        ("src/api/internal/A.kt", "package api.internal\nclass A\n"),
    ];
    let typescript = [
        ("src/api/index.ts", "export * from './internal/a';\n"),
        ("src/api/internal/a.ts", "export const a = 1;\n"),
    ];
    let at_the_root = [
        ("index.ts", "export * from './internal/a';\n"),
        ("internal/a.ts", "export const a = 1;\n"),
    ];
    let python = [
        ("src/api/__init__.py", "from api.internal.a import A\n"),
        // An entry file hides the others from every package but the parent.
        ("src/api/internal/__init__.py", ""),
        ("src/api/internal/a.py", "A = 1\n"),
    ];
    let c = [
        ("src/api/api.c", "#include \"internal/a.h\"\n"),
        ("src/api/internal/a.h", "int a(void);\n"),
    ];
    let go = [
        ("go.mod", "module example.com/demo\n\ngo 1.21\n"),
        (
            "api/api.go",
            "package api\n\nimport \"example.com/demo/api/impl\"\n\nvar A = impl.A\n",
        ),
        ("api/impl/a.go", "package impl\n\nvar A = 1\n"),
    ];
    let rust = [
        RUST[0],
        ("src/lib.rs", "mod internal;\npub use crate::internal::a;\n"),
        ("src/internal.rs", "pub fn a() {}\n"),
    ];
    for files in [
        &java[..],
        &csharp,
        &kotlin,
        &typescript,
        &at_the_root,
        &python,
        &c,
        &go,
        &rust,
    ] {
        assert_eq!(internal_imports(files), (0, 1), "{}", files[0].0);
    }
}

#[test]
fn only_the_parent_of_an_internal_package_may_use_it() {
    let internal = ("src/api/internal/a.ts", "export const a = 1;\n");
    let deep = ("src/api/internal/store/impl/b.ts", "export const b = 1;\n");
    let file = ("src/api/internal/impl.ts", "export const c = 1;\n");
    for (importer, target, expected) in [
        ("src/app/x.ts", "../api/internal/a", 1),
        ("src/x.ts", "./api/internal/a", 1),
        ("src/api/web/x.ts", "../internal/a", 1),
        ("src/api/x.ts", "./internal/a", 0),
        // Each internal package belongs to the one right above it.
        ("src/api/x.ts", "./internal/store/impl/b", 1),
        ("src/api/internal/store/x.ts", "./impl/b", 0),
        ("src/api/x.ts", "./internal/impl", 1),
    ] {
        let source = format!("import '{target}';\n");
        let found = internal_imports(&[internal, deep, file, (importer, &source)]);
        assert_eq!(found, (expected, 1), "{importer} -> {target}");
    }
    // Below an internal package, everything belongs to its parent.
    let source = "import './internal/store/c';\n";
    let store = ("src/api/internal/store/c.ts", "export const c = 1;\n");
    assert_eq!(internal_imports(&[store, ("src/api/x.ts", source)]), (0, 1));
}

#[test]
fn packages_in_one_internal_package_use_each_other() {
    let ts = |importer: &'static str, target: &str| {
        let source = format!("import '{target}';\n");
        let files = [
            ("src/api/internal/a/a.ts", "export {};\n"),
            ("src/api/internal/b/impl/b.ts", "export {};\n"),
            ("src/api/internal/root.ts", "export {};\n"),
            (importer, &source),
        ];
        let within = rule("no_internal_imports: true", &files);
        let closed = rule("no_internal_imports: {allow_within: false}", &files);
        (within.len(), closed.len())
    };
    assert_eq!(ts("src/api/internal/c/x.ts", "../a/a"), (0, 1));
    assert_eq!(ts("src/api/internal/c/x.ts", "../root"), (0, 1));
    assert_eq!(ts("src/api/internal/x.ts", "./a/a"), (0, 1));
    // `impl` belongs to `b`, and the parent keeps a setting of its own.
    assert_eq!(ts("src/api/internal/c/x.ts", "../b/impl/b"), (1, 1));
    assert_eq!(ts("src/api/x.ts", "./internal/a/a"), (0, 0));
    assert_eq!(
        ts("src/web/internal/x.ts", "../../api/internal/a/a"),
        (1, 1)
    );
    let java = [
        (
            "src/api/internal/a/S.java",
            "package api.internal.a;\npublic class S {}\n",
        ),
        (
            "src/api/internal/b/T.java",
            "package api.internal.b;\nimport api.internal.a.S;\nclass T { S s; }\n",
        ),
    ];
    assert_eq!(rule("no_internal_imports: true", &java).len(), 0);
    let closed = rule("no_internal_imports: {allow_within: false}", &java);
    assert_eq!(closed.len(), 1, "{closed:#?}");
}

#[test]
fn csharp_internal_namespaces_start_with_a_capital_letter() {
    let files = [
        (
            "src/Shop/Internal/S.cs",
            "namespace Acme.Shop.Internal;\npublic class S {}\n",
        ),
        (
            "src/Shop/Api.cs",
            "namespace Acme.Shop;\nclass Api { Acme.Shop.Internal.S s; }\n",
        ),
        (
            "src/App/App.cs",
            "namespace Acme.App;\nclass App { Acme.Shop.Internal.S s; }\n",
        ),
    ];
    let found = rule("no_internal_imports: true", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("package Acme.App "), "{found:#?}");
    // Configured names count as they are written.
    let config = "rules: {no_internal_imports: true}\nencapsulation: {internal_names: [hidden]}\n";
    assert_eq!(findings(config, &files), [""; 0]);
    let java = [
        (
            "src/api/Internal/S.java",
            "package api.Internal;\npublic class S {}\n",
        ),
        (
            "src/app/App.java",
            "package app;\nimport api.Internal.S;\nclass App { S s; }\n",
        ),
    ];
    assert_eq!(rule("no_internal_imports: true", &java), [""; 0]);
}

#[test]
fn an_override_can_close_internal_packages_to_their_parents() {
    let files = [
        ("a/x.ts", "import './internal/i';\n"),
        ("a/internal/i.ts", "export {};\n"),
        ("b/x.ts", "import './internal/i';\n"),
        ("b/internal/i.ts", "export {};\n"),
    ];
    let config = "rules: {no_internal_imports: true}\noverrides: [{paths: ['b/**'], rules: {no_internal_imports: {allow_parent: false}}}]\n";
    let found = findings(config, &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("package b "), "{found:#?}");
}

/// Two modules of a build may hold the same class.
#[test]
fn an_import_of_a_type_in_two_source_trees_is_a_dependency() {
    let port = "package com.acme.api;\npublic interface Port {}\n";
    let files = [
        ("modA/com/acme/api/Port.java", port),
        ("modB/com/acme/api/Port.java", port),
        (
            "modB/com/acme/impl/PortImpl.java",
            "package com.acme.impl;\nimport com.acme.api.Port;\npublic class PortImpl implements Port {}\n",
        ),
    ];
    let found = rule(
        "forbidden_dependencies: {forbidden: [{from: com.acme.impl, to: com.acme.api}]}",
        &files,
    );
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("com.acme.api"), "{found:#?}");
}
