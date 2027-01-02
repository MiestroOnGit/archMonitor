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
    assert_eq!(result["findings"][0]["line"], 1);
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
