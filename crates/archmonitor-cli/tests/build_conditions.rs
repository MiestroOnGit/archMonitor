//! No path or count may combine files from incompatible builds.
use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn project(config: &str, files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "archmonitor.yaml",
        &format!("version: 1\nseverity: error\n{config}"),
    );
    for (path, source) in files {
        write(path, source);
    }
    dir
}

fn check(dir: &TempDir, code: i32) -> Value {
    let checked = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--fail-on", "warn"])
        .assert()
        .code(code);
    serde_json::from_slice(&checked.get_output().stdout).unwrap()
}

#[test]
fn a_cycle_must_fit_one_go_build() {
    let dir = project(
        "rules: {no_package_cycles: true}",
        &[
            ("go.mod", "module example.org/code\ngo 1.23\n"),
            ("a/a.go", "package a\n"),
            ("b/b.go", "package b\n"),
            (
                "a/use_linux_amd64.go",
                "package a\nimport _ \"example.org/code/b\"\n",
            ),
            (
                "b/use_windows.go",
                "package b\nimport _ \"example.org/code/a\"\n",
            ),
        ],
    );
    check(&dir, 0);
    fs::rename(
        dir.path().join("b/use_windows.go"),
        dir.path().join("b/use_linux.go"),
    )
    .unwrap();
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["related"].as_array().unwrap().len(), 2);
    assert!(found[0]["builds"]
        .as_array()
        .unwrap()
        .iter()
        .any(|name| name.as_str().unwrap().contains("goos=linux")));
}

#[test]
fn named_go_tags_and_suffixes_apply_together() {
    let dir=project("build_configurations:\n  on: {goos: linux, tags: [cloud]}\n  off: {goos: linux}\n  other: {goos: windows, tags: [cloud]}\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: a, external: vendor}]\n",&[
        ("a/use_linux.go","//go:build cloud && !local\n\npackage a\nimport _ \"vendor/sdk\"\n"),
        ("a/empty.go","package a\n")
    ]);
    assert_eq!(
        check(&dir, 1)["findings"][0]["builds"],
        serde_json::json!(["on"])
    );
}

#[test]
fn csharp_checks_each_arm_at_its_own_line() {
    let dir=project("build_configurations:\n  debug: {symbols: [DEBUG, QA]}\n  qa: {symbols: [QA]}\n  release: {}\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: app, external: Vendor}]\n",&[
        ("app/Program.cs","#if DEBUG\nusing Vendor.Debug;\n#elif QA\nusing Vendor.QA;\n#else\nusing Vendor.Release;\n#endif\nnamespace app {class C{}}\n")
    ]);
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 3, "{report}");
    for (line, build) in [(2, "debug"), (4, "qa"), (6, "release")] {
        assert!(
            found
                .iter()
                .any(|f| f["line"] == line && f["builds"] == serde_json::json!([build])),
            "{report}"
        );
    }
}

#[test]
fn unknown_conditions_only_produce_notes() {
    let dir = project(
        "rules: {forbidden_dependencies: {forbidden: [{from: a, to: b}]}}",
        &[
            (
                "a/app.c",
                "#if VERSION > 12\n#include \"../b/b.h\"\n#endif\n",
            ),
            ("b/b.h", "void f(void);\n"),
        ],
    );
    let report = check(&dir, 0);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("VERSION > 12")));
}

#[test]
fn cannot_add_incompatible_dependencies_to_fan_out() {
    let dir = project(
        "rules: {max_package_fan_out: 1}",
        &[
            (
                "a/app.cpp",
                "#ifdef BLUE\n#include \"../b/x.h\"\n#else\n#include \"../c/x.h\"\n#endif\n",
            ),
            ("b/x.h", "void f();\n"),
            ("c/x.h", "void g();\n"),
        ],
    );
    check(&dir, 0);
    fs::write(
        dir.path().join("a/app.cpp"),
        "#ifdef BLUE\n#include \"../b/x.h\"\n#endif\n#include \"../c/x.h\"\n",
    )
    .unwrap();
    let report = check(&dir, 1);
    assert_eq!(report["findings"][0]["value"], 2);
}

#[test]
fn rust_gates_both_modules_and_inline_uses() {
    let dir=project("build_configurations:\n  linux: {features: [db], target_os: linux}\n  win: {target_os: windows}\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: '**', external: 'std::fs'}]\n",&[
        ("src/lib.rs","#[cfg(all(unix,feature=\"db\"))]\nmod platform;\n#[cfg_attr(windows, cfg(feature=\"db\"))]\nfn read() {std::fs::read(\"test\");}\n"),
        ("src/platform.rs","use std::fs::File;\n")
    ]);
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{report}");
    assert!(
        found
            .iter()
            .all(|item| item["builds"] == serde_json::json!(["linux"])),
        "{report}"
    );
}

#[test]
fn a_feasible_path_survives_an_impossible_shortcut() {
    let dir = project(
        "rules:\n  forbidden_dependencies:\n    forbidden: [{from: a, to: db, indirect: true}]\n",
        &[
            (
                "a/start.c",
                "#if RELEASE\n#include \"../short/x.h\"\n#endif\n#include \"../other/a.h\"\n",
            ),
            (
                "short/x.h",
                "#if !RELEASE\n#include \"../db/db.h\"\n#endif\n",
            ),
            ("other/a.h", "#include \"../next/b.h\"\n"),
            ("next/b.h", "#include \"../db/db.h\"\n"),
            ("db/db.h", "void f(void);\n"),
        ],
    );
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["related"].as_array().unwrap().len(), 3);
    assert_eq!(found[0]["line"], 4);
    fs::write(dir.path().join("next/b.h"), "").unwrap();
    check(&dir, 0);
}

#[test]
fn invalid_builds_are_errors() {
    let dir = project(
        "build_configurations: {production: {goos: ''}}",
        &[("main.go", "package main\n")],
    );
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .assert()
        .code(2);
}

#[test]
fn sample_complete_builds_after_the_matrix_limit() {
    let dir = project(
        "rules: {no_package_cycles: true}",
        &[
            (
                "a/main.h",
                "#ifdef FLAG0\n#include \"../b/api.h\"\n#endif\n",
            ),
            ("b/api.h", "#include \"../a/main.h\"\n"),
        ],
    );
    for number in 1..=6 {
        fs::write(
            dir.path().join(format!("f{number}.h")),
            format!("#ifdef FLAG{number}\nvoid f{number}();\n#endif\n"),
        )
        .unwrap();
    }
    let report = check(&dir, 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("sampling")));
    fs::write(
        dir.path().join("b/api.h"),
        "#ifndef FLAG0\n#include \"../a/main.h\"\n#endif\n",
    )
    .unwrap();
    check(&dir, 0);
}

#[test]
fn the_same_cycle_can_have_different_witnesses() {
    let dir=project("build_configurations: {debug: {symbols: [DEBUG]}, release: {}}\nrules: {no_package_cycles: true}",&[
        ("a/main.h","#include \"../b/api.h\"\n"),
        ("b/api.h","#ifdef DEBUG\n#include \"../a/main.h\"\n#else\n#include \"../a/main.h\"\n#endif\n"),
    ]);
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{report}");
    for (build, line) in [("debug", 2), ("release", 4)] {
        let item = found
            .iter()
            .find(|item| item["builds"] == serde_json::json!([build]))
            .unwrap();
        assert_eq!(item["related"][1]["line"], line);
    }
}

#[test]
fn inactive_mod_declarations_are_not_restored_by_comments() {
    let dir=project(r#"
build_configurations: {release: {}, debug: {features: [foo]}}
rules: {forbidden_dependencies: {forbidden: [{from: "**", external: "std::fs"}]}}
"#,&[
        ("src/lib.rs","#[cfg(feature=\"foo\")]\nmod foo; // mod foo; module gated by configuration\nmod bar;\n"),
        ("src/foo.rs","use std::fs::File;"),
        ("src/bar.rs","fn hello() {}"),
    ]);
    let report = check(&dir, 1);
    assert_eq!(
        report["findings"][0]["builds"],
        serde_json::json!(["debug"])
    );
}

#[test]
fn incompatible_legacy_go_tags_are_exclusive() {
    let dir = project(
        "rules: {no_package_cycles: true}",
        &[
            ("go.mod", "module example.org/code\ngo 1.18\n"),
            ("a/a.go", "package a\n"),
            ("b/b.go", "package b\n"),
            (
                "a/connection.go",
                "// +build linux,!local\n\npackage a\nimport _ \"example.org/code/b\"\n",
            ),
            (
                "b/connection.go",
                "// +build windows\n\npackage b\nimport _ \"example.org/code/a\"\n",
            ),
        ],
    );
    check(&dir, 0);
    fs::write(
        dir.path().join("b/connection.go"),
        "// +build windows linux\n\npackage b\nimport _ \"example.org/code/a\"\n",
    )
    .unwrap();
    check(&dir, 1);
}
