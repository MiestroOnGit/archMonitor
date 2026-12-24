//! Imports that must reach the rules, checked through the built binary.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

const DOMAIN_TO_STORE: &str = "version: 1\nroots: [src]\nseverity: error\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: domain, to: store}]\n";

fn check(config: &str, files: &[(&str, &str)]) -> String {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for (relative, contents) in files {
        let path = dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap()
}

const NO_CYCLES: &str = "roots: [src]\nseverity: error\nrules: {no_package_cycles: true}\n";

/// `src/util` uses `src/app` and has headers with the names of system headers.
const UTIL_USES_APP: [(&str, &str); 4] = [
    ("src/app/app.h", "int app(void);\n"),
    ("src/util/util.c", "#include \"../app/app.h\"\n"),
    ("src/util/string.h", "int util_len(const char *s);\n"),
    ("src/util/time.h", "long util_now(void);\n"),
];

#[track_caller]
fn assert_flagged(importer: &str, import: &str, target: &str) {
    let stdout = check(DOMAIN_TO_STORE, &[(importer, import), (target, "")]);
    let expected = format!("error forbidden_dependencies {importer}:1");
    assert!(stdout.contains(&expected), "{import}\n{stdout}");
}

#[test]
fn dotted_file_names_resolve() {
    let import = "import '../store/user.service';\n";
    assert_flagged("src/domain/a.ts", import, "src/store/user.service.ts");
    assert_flagged("src/domain/a.js", import, "src/store/user.service.js");
}

#[test]
fn compiled_names_resolve_to_their_source() {
    for (specifier, target) in [("a.js", "a.ts"), ("a.jsx", "a.tsx")] {
        assert_flagged(
            "src/domain/b.ts",
            &format!("import '../store/{specifier}';\n"),
            &format!("src/store/{target}"),
        );
    }
}

#[test]
fn typescript_and_javascript_depend_on_each_other() {
    assert_flagged(
        "src/domain/a.ts",
        "import '../store/db';\n",
        "src/store/db.js",
    );
    assert_flagged(
        "src/domain/a.js",
        "require('../store/db');\n",
        "src/store/db.ts",
    );
}

#[test]
fn a_comment_before_the_module_name_keeps_the_import() {
    let import = "import(/* webpackChunkName: \"db\" */ '../store/db');\n";
    assert_flagged("src/domain/a.ts", import, "src/store/db.ts");
    assert_flagged("src/domain/a.js", import, "src/store/db.js");
    let require = "require(/* not bundled */ '../store/db');\n";
    assert_flagged("src/domain/a.js", require, "src/store/db.js");
}

#[test]
fn aliases_of_a_referenced_tsconfig_resolve() {
    // The root config of a Vite project only names the configs with the aliases.
    for importer in ["src/domain/a.ts", "src/domain/a.js"] {
        let files = [
            (
                "tsconfig.json",
                r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }"#,
            ),
            (
                "tsconfig.app.json",
                r#"{ "compilerOptions": { "paths": { "@store/*": ["src/store/*"] } } }"#,
            ),
            (importer, "import '@store/db';\n"),
            ("src/store/db.ts", ""),
        ];
        let stdout = check(DOMAIN_TO_STORE, &files);
        let expected = format!("error forbidden_dependencies {importer}:1");
        assert!(stdout.contains(&expected), "{stdout}");
    }
}

#[test]
fn importing_a_spec_file_counts_as_a_test_dependency() {
    let stdout = check(
        "roots: [src]\nseverity: error\nrules:\n  no_production_depends_on_test: true\n",
        &[
            ("src/app/a.ts", "import './b.spec';\n"),
            ("src/app/b.spec.ts", ""),
        ],
    );
    assert!(
        stdout.contains("error no_production_depends_on_test src/app/a.ts:1"),
        "{stdout}"
    );
}

#[test]
fn an_angle_include_of_a_system_header_is_no_project_include() {
    for app in ["src/app/app.c", "src/app/app.cpp"] {
        let with = |includes| [&UTIL_USES_APP[..], &[(app, includes)]].concat();
        let system = check(NO_CYCLES, &with("#include <string.h>\n#include <time.h>\n"));
        assert!(system.contains("0 error(s)"), "{app}\n{system}");
        let project = check(NO_CYCLES, &with("#include \"../util/string.h\"\n"));
        assert!(
            project.contains("error no_package_cycles"),
            "{app}\n{project}"
        );
    }
}

#[test]
fn an_include_path_of_the_build_finds_a_header_with_a_system_name() {
    let commands = r#"[{"directory": ".", "file": "src/app/app.c", "arguments": ["cc", "-Isrc/util", "-c", "src/app/app.c"]}]"#;
    let files = [
        ("compile_commands.json", commands),
        ("src/app/app.c", "#include <string.h>\n"),
    ];
    let stdout = check(NO_CYCLES, &[&UTIL_USES_APP[..], &files].concat());
    assert!(stdout.contains("error no_package_cycles"), "{stdout}");
}

#[test]
fn python_relative_imports_reach_the_project_root() {
    let config = "severity: error\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: domain, to: store}]\n";
    let store = [
        ("store/__init__.py", ""),
        ("store/db.py", "class Db:\n    pass\n"),
    ];
    for import in [
        "from .. import store\n",
        "from ..store import db\n",
        "from ..store.db import Db\n",
    ] {
        let files = [&[("domain/a.py", import)], &store[..]].concat();
        let stdout = check(config, &files);
        let expected = "error forbidden_dependencies domain/a.py:1";
        assert!(stdout.contains(expected), "{import}\n{stdout}");
    }
}

#[test]
fn python_imports_find_modules_below_another_source_root() {
    let to_source = "roots: [src, tests]\nseverity: error\nrules:\n  forbidden_dependencies:\n    skip_tests: false\n    forbidden: [{from: tests, to: src/pkg}]\n";
    let stdout = check(
        to_source,
        &[
            ("src/pkg/a.py", "class A:\n    pass\n"),
            ("tests/test_a.py", "from pkg.a import A\n"),
        ],
    );
    let expected = "error forbidden_dependencies tests/test_a.py:1";
    assert!(stdout.contains(expected), "{stdout}");

    // Both roots have a package `common`, and only one has its module `db`.
    let to_library = "roots: [app, libs]\nseverity: error\nrules:\n  forbidden_dependencies:\n    forbidden: [{from: app, to: libs/common}]\n";
    for import in [
        "import common.db\n",
        "from common.db import Db\n",
        "from common import db\n",
    ] {
        let files = [
            ("app/common/__init__.py", ""),
            ("app/domain/a.py", import),
            ("libs/common/__init__.py", ""),
            ("libs/common/db.py", "class Db:\n    pass\n"),
        ];
        let stdout = check(to_library, &files);
        let expected = "error forbidden_dependencies app/domain/a.py:1";
        assert!(stdout.contains(expected), "{import}\n{stdout}");
    }
}
