use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn run(config_file: &str, config: &str, files: &[(&str, &str)], status: i32) -> Value {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files.iter().chain(&[(config_file, config)]) {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--fail-on", "warn"])
        .assert()
        .code(status);
    if status == 2 {
        let error = String::from_utf8_lossy(&output.get_output().stderr);
        assert!(error.contains("entry_files"), "{error}");
        return Value::Null;
    }
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

fn check(root: &str, files: &[(&str, &str)], status: i32) -> Value {
    let config =
        format!("severity: error\nrules:\n  no_unreachable_files: {{entry_files: ['{root}']}}");
    run("archmonitor.yaml", &config, files, status)
}

#[test]
fn isolated_cycles_need_a_production_path() {
    let mut files = [
        ("src/main.ts", "import './side';"),
        ("src/side.js", "export {};"),
        ("src/a.ts", "import './b';"),
        ("src/b.ts", "import './a';"),
        ("src/a.test.ts", "import './a';"),
        ("src/lib.d.ts", "declare const ok: boolean;"),
        ("vite.config.ts", "export {};"),
        ("src/test/only.ts", "import '../b';"),
    ];
    let report = check("src/main.*", &files, 1);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["file"], "src/a.ts");
    assert_eq!(findings[1]["file"], "src/b.ts");
    assert_eq!(findings[0]["rule_id"], "no_unreachable_files");
    files[1].1 = "import './a';";
    check("src/main.*", &files, 0);
}

#[test]
fn each_root_must_match_production_code() {
    let files = [
        ("src/app.ts", "export {};"),
        ("src/main.test.ts", "export {};"),
    ];
    for rule in [
        "true",
        "{entry_files: []}",
        "{entry_files: [missing.ts]}",
        "{entry_files: [src/app.ts, src/main.test.ts]}",
    ] {
        run(
            "archmonitor.yaml",
            &format!("rules:\n  no_unreachable_files: {rule}"),
            &files,
            2,
        );
    }
    run(
        "archmonitor.toml",
        "[rules.no_unreachable_files]\nentry_files = [\"src/app.ts\"]",
        &files,
        0,
    );
}

#[test]
fn package_initializers_and_header_includes_are_reachable() {
    check(
        "app.py",
        &[
            ("app.py", "import shop.api"),
            ("shop/api.py", ""),
            ("shop/__init__.py", "from . import state"),
            ("shop/state.py", ""),
        ],
        0,
    );
    check(
        "main.c",
        &[
            ("main.c", "#include \"api.h\"\n"),
            ("api.h", "#include \"types.h\"\n"),
            ("types.h", "struct T;\n"),
        ],
        0,
    );
}

#[test]
fn rust_reachability_needs_a_load_and_handles_uncertain_macros() {
    let mut files = [
        (
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"",
        ),
        (
            "src/lib.rs",
            "#[path = \"part.rs\"] mod active;\nuse crate::unused::Data;",
        ),
        ("src/part.rs", "include!(\"body.rs\");"),
        ("src/body.rs", "pub struct Body;"),
        ("src/unused.rs", "pub struct Data;"),
    ];
    let report = check("src/lib.rs", &files, 1);
    assert_eq!(report["findings"][0]["file"], "src/unused.rs");
    files[1].1 =
        "#[path = \"part.rs\"] mod active;\nmacro_rules! load { () => { mod unused; } }\nload!();";
    check("src/lib.rs", &files, 0);
    files[1].1 =
        "#[path = \"part.rs\"] mod active;\nmacro_rules! load { ($x:ident) => { mod unused; } }";
    let report = check("src/lib.rs", &files, 0);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("macro expansion")));
}
