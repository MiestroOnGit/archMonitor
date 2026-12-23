//! Code that a check used to pass over, or to report without a reason.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

fn project(config: &str, files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn report(dir: &TempDir) -> serde_json::Value {
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The messages of a check.
fn check(dir: &TempDir) -> Vec<String> {
    let report = report(dir);
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 0);
    let findings = report["findings"].as_array().unwrap().iter();
    let message = |item: &serde_json::Value| item["message"].as_str().unwrap().to_string();
    findings.map(message).collect()
}

fn findings(config: &str, files: &[(&str, &str)]) -> Vec<String> {
    check(&project(config, files))
}

#[cfg(unix)]
#[test]
fn linked_files_are_checked_once() {
    use std::os::unix::fs::symlink;

    // Bazel links every source from a directory outside.
    let sources = project("", &[("A.java", "class A {}\n")]);
    let dir = project(
        "roots: [src]\nrules: {max_lines_per_file: 0}\n",
        &[("src/B.java", "class B {}\n")],
    );
    let src = dir.path().join("src");
    symlink(sources.path().join("A.java"), src.join("A.java")).unwrap();
    symlink(src.join("B.java"), src.join("SameAsB.java")).unwrap();
    symlink(src.join("Missing.java"), src.join("Broken.java")).unwrap();
    let found = check(&dir);
    assert_eq!(found.len(), 2, "{found:#?}");
}

#[test]
fn a_c_file_depends_on_headers_of_a_cpp_project() {
    let files = [
        ("app/main.c", "#include \"../lib/internal/util.h\"\n"),
        ("lib/internal/util.h", "int u(void);\n"),
        ("other/x.cpp", "int y();\n"),
    ];
    let found = findings("rules: {no_internal_imports: true}\n", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
}

#[test]
fn a_type_with_a_macro_before_its_name_is_no_function() {
    let files = [
        (
            "src/sink.hpp",
            "class MYLIB_EXPORT Sink {\npublic:\n    virtual ~Sink() = default;\n    virtual void write(int x) = 0;\n};\n",
        ),
        (
            "src/point.c",
            "struct PACKED point {\n    int x;\n    int y;\n};\n",
        ),
    ];
    let config = "rules: {max_function_lines: 1, max_types_per_file: 0}\n";
    let found = findings(config, &files);
    assert_eq!(found.len(), 2, "{found:#?}");
    let is_type = |message: &String| message.contains("contains 1 top-level type(s)");
    assert!(found.iter().all(is_type), "{found:#?}");
}

#[test]
fn types_in_every_place_of_their_package_are_public() {
    let config = "rules: {no_internal_imports: true}\n";
    let java = [
        ("core/com/x/util/A.java", "package com.x.util;\npublic class A {}\n"),
        ("web/com/x/util/B.java", "package com.x.util;\npublic class B {}\n"),
        (
            "web/com/x/ui/U.java",
            "package com.x.ui;\nimport com.x.util.A;\nimport com.x.util.B;\nclass U { A a; B b; }\n",
        ),
    ];
    assert_eq!(findings(config, &java), [""; 0]);
    let csharp = [
        (
            "src/Shop/Order.cs",
            "namespace Acme.Shop;\npublic class Order {}\n",
        ),
        (
            "src/App/App.cs",
            "namespace Acme.App;\nclass App { Acme.Shop.Order o; }\n",
        ),
        (
            "src/Api/internal/S.cs",
            "namespace Acme.Api.internal;\npublic class S {}\n",
        ),
    ];
    assert_eq!(findings(config, &csharp), [""; 0]);
    let internal = (
        "src/App/B.cs",
        "namespace Acme.App;\nclass B { Acme.Api.internal.S s; }\n",
    );
    let found = findings(config, &[&csharp[..], &[internal]].concat());
    assert_eq!(found.len(), 1, "{found:#?}");
}

#[test]
fn path_settings_reach_packages_without_directories_of_their_name() {
    let config = "rules: {max_types_per_package: 1, max_package_width: 0}\noverrides:\n  - paths: ['src/**']\n    rules: {max_types_per_package: 2, max_package_width: 2}\n";
    let two_types = "public class Order {}\npublic class Item {}\n";
    for (path, header) in [
        ("src/Shop/Order.cs", "namespace Acme.Shop;\n"),
        ("src/Acme.Shop/Order.cs", "namespace Acme.Shop;\n"),
        ("src/shop/Order.java", "package com.acme.shop;\n"),
        ("src/com/acme/shop/Order.java", "package com.acme.shop;\n"),
    ] {
        let source = format!("{header}{two_types}");
        assert_eq!(findings(config, &[(path, &source)]), [""; 0], "{path}");
    }
}

#[test]
fn the_fullest_directory_of_a_package_sets_its_width() {
    let files = [
        ("core/util/A.java", "package util;\nclass A {}\n"),
        ("web/util/B.java", "package util;\nclass B {}\n"),
        ("web/util/C.java", "package util;\nclass C {}\n"),
        ("web/util/D.java", "package util;\nclass D {}\n"),
    ];
    let found = findings("rules: {max_package_width: 2}\n", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("has width 3"), "{found:#?}");
}

#[test]
fn dependency_rules_skip_excluded_files() {
    let files = [
        (
            "src/api/Api.java",
            "package api;\nimport domain.Domain;\npublic class Api { Domain d; }\n",
        ),
        (
            "src/domain/Domain.java",
            "package domain;\npublic class Domain {}\n",
        ),
        (
            "src/domain/Legacy.java",
            "package domain;\nimport api.Api;\nimport org.lib.X;\nclass Legacy { Api a; X x; }\n",
        ),
    ];
    for (rule, settings, count) in [
        ("package_dependency_direction", "layers: [api, domain]", 1),
        (
            "forbidden_dependencies",
            "forbidden: [{from: domain, to: api}, {from: domain, external: org.lib}]",
            2,
        ),
        ("no_package_cycles", "enabled: true", 1),
    ] {
        let config =
            |exclude: &str| format!("rules: {{{rule}: {{{settings}, exclude: [{exclude}]}}}}\n");
        assert_eq!(findings(&config(""), &files).len(), count, "{rule}");
        let excluded = findings(&config("src/domain/Legacy.java"), &files);
        assert_eq!(excluded, [""; 0], "{rule}");
        // Only the import counts, not what it points at.
        assert_eq!(
            findings(&config("src/api/Other.java"), &files).len(),
            count,
            "{rule}"
        );
    }
}

#[test]
fn fan_out_skips_imports_in_excluded_files() {
    let files = [
        (
            "src/app/gen.ts",
            "import { b } from '../b/b';\nexport const g = b;\n",
        ),
        (
            "src/app/main.ts",
            "import { a } from '../a/a';\nexport const x = a;\n",
        ),
        ("src/a/a.ts", "export const a = 1;\n"),
        ("src/b/b.ts", "export const b = 1;\n"),
    ];
    let config = |max: u32, exclude: &str| {
        format!("rules: {{max_package_fan_out: {{max: {max}, exclude: [{exclude}]}}}}\n")
    };
    let found = findings(&config(1, ""), &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("depends on 2 other"), "{found:#?}");
    assert_eq!(findings(&config(1, "'**/gen.ts'"), &files), [""; 0]);
    // Only the import counts, not what it points at.
    assert_eq!(findings(&config(1, "src/b/b.ts"), &files).len(), 1);

    // The finding names a file that the rule checks.
    let report = report(&project(&config(0, "'**/gen.ts'"), &files));
    let finding = &report["findings"][0];
    assert_eq!(finding["file"], "src/app/main.ts", "{report:#}");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("depends on 1 other"), "{message}");
}

#[test]
fn kotlin_classes_on_one_line_are_read() {
    let source = "class A { val x = 1 }\nobject B { init { println() } }\nclass C : P { override fun f() { g() } }\ninterface P { fun f() }\nenum class E { X, Y; val z = 1 }\n";
    let found = findings("rules: {max_types_per_file: 1}\n", &[("a.kt", source)]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("contains 5 "), "{found:#?}");
    let nested = "class A { companion object { class B } }\n";
    let found = findings("rules: {no_nested_types: true}\n", &[("a.kt", nested)]);
    assert_eq!(found.len(), 1, "{found:#?}");
}

#[test]
fn overlapping_roots_check_a_file_once() {
    let files = [("src/api/A.java", "class A {}\n")];
    let config = "roots: [., src, src/api]\nrules: {max_lines_per_file: 0}\n";
    assert_eq!(findings(config, &files).len(), 1);
}

#[test]
fn an_ignored_config_above_a_root_does_not_apply() {
    let relaxed = "rules: {max_lines_per_file: false}\n";
    let files = [
        ("mod/archmonitor.yaml", relaxed),
        ("mod/src/A.java", "class A {}\n"),
    ];
    let ignore = (".gitignore", "mod/archmonitor.yaml\n");
    let config = "roots: [mod/src]\nrules: {max_lines_per_file: 0}\n";
    for in_repository in [true, false] {
        let count = |files: &[(&str, &str)]| {
            let dir = project(config, files);
            if in_repository {
                fs::create_dir(dir.path().join(".git")).unwrap();
            }
            check(&dir).len()
        };
        assert_eq!(count(&files), 0, "{in_repository}");
        assert_eq!(
            count(&[&files[..], &[ignore]].concat()),
            1,
            "{in_repository}"
        );
    }
}

#[test]
fn only_crates_with_checked_files_are_packages() {
    let manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
    let files = [
        ("app/Cargo.toml", manifest),
        ("app/src/lib.rs", "mod a;\n"),
        ("app/src/a.rs", "pub fn a() {}\n"),
        // Another checkout of the same crate.
        (".copies/app/Cargo.toml", manifest),
        (".copies/app/src/lib.rs", "mod a;\n"),
    ];
    let dir = project("roots: [app]\nrules: {max_package_width: 0}\n", &files);
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["graph", "--format", "json"])
        .output()
        .unwrap();
    let graph = String::from_utf8(output.stdout).unwrap();
    assert!(graph.contains("app/src/lib.rs"), "{graph}");
    assert!(!graph.contains(".copies"), "{graph}");
}

#[test]
fn a_rust_binary_beside_a_library_keeps_its_cycles() {
    let config = "rules: {no_package_cycles: true}\n";
    let manifest = "[package]\nname = \"foo\"\nversion = \"0.1.0\"\n";
    let a = "pub fn run() { crate::b::helper(); }\n";
    let b = "pub fn helper() { crate::a::run(); }\n";
    let main = "mod a;\nmod b;\nfn main() { a::run(); }\n";
    let binary = [
        ("Cargo.toml", manifest),
        ("src/main.rs", main),
        ("src/a.rs", a),
        ("src/b.rs", b),
    ];
    let found = findings(config, &binary);
    assert_eq!(found.len(), 1, "{found:#?}");
    // `crate` in `src/a.rs` is still the binary, not the library beside it.
    let library = ("src/lib.rs", "pub fn lib_fn() {}\n");
    let found = findings(config, &[&binary[..], &[library]].concat());
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("foo::bin::foo::b"), "{found:#?}");
    // A directory in `src/bin` holds a binary, too. By default, `bin` is excluded.
    let tool = [
        ("Cargo.toml", manifest),
        ("src/bin/tool/main.rs", main),
        ("src/bin/tool/a.rs", a),
        ("src/bin/tool/b.rs", b),
        library,
    ];
    let found = findings(&format!("exclude: [target]\n{config}"), &tool);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("tool::a -> tool::b"), "{found:#?}");
}

#[test]
fn rust_workspace_members_are_found_as_cargo_finds_them() {
    let package = |name: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    let (api, db, store) = (package("shop-api"), package("shop-db"), package("store"));
    // Cargo makes a path dependency below the workspace a member.
    let db = format!("{db}[dependencies]\nstore = {{ path = \"../libs/store\" }}\n");
    let xtask = package("xtask");
    let files = [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"shop-*\", \"xtask\"]\n",
        ),
        ("shop-api/Cargo.toml", api.as_str()),
        ("shop-api/src/lib.rs", "pub fn a() { shop_db::d(); }\n"),
        ("shop-db/Cargo.toml", db.as_str()),
        ("shop-db/src/lib.rs", "pub fn d() { store::s(); }\n"),
        ("libs/store/Cargo.toml", store.as_str()),
        ("libs/store/src/lib.rs", "pub fn s() { shop_api::a(); }\n"),
        ("xtask/Cargo.toml", xtask.as_str()),
        ("xtask/src/main.rs", "fn main() {}\n"),
    ];
    let found = findings("rules: {no_package_cycles: true}\n", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    let cycle = "shop_api -> shop_db -> store -> shop_api";
    assert!(found[0].contains(cycle), "{found:#?}");
}

#[cfg(unix)]
#[test]
fn directory_links_that_lead_back_up_do_not_stall_a_rust_check() {
    use std::os::unix::fs::symlink;

    let manifest = "[package]\nname = \"one\"\nversion = \"0.1.0\"\n";
    let files = [("Cargo.toml", manifest), ("src/lib.rs", "pub fn f() {}\n")];
    let dir = project("roots: [src]\nrules: {max_lines_per_file: 0}\n", &files);
    // One such link ends when a path gets too long. Each further one doubles
    // the number of paths that are that long.
    for name in ["a", "b", "c"] {
        fs::create_dir(dir.path().join(name)).unwrap();
        symlink("..", dir.path().join(name).join("up")).unwrap();
    }
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .timeout(std::time::Duration::from_secs(30))
        .assert()
        .success()
        .stdout(predicates::str::contains("1 warning(s) in 1 file(s)"));
}
