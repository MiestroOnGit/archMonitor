//! Imports in test code do not count as dependencies of the production package.

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

type Files<'a> = &'a [(&'a str, &'a str)];

const TEST_TARGETS: &str = "  no_production_depends_on_test: true\n";
const PACKAGES: &str = "  no_package_cycles: true
  max_package_fan_out: 0
  package_dependency_direction: {may_depend_on: {domain: []}}
  forbidden_dependencies: {forbidden: [{from: domain, to: api}, {from: domain, external: \"*mock*\"}]}
";

/// The findings as `rule file:line`, sorted.
fn findings(rules: &str, files: Files<'_>) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = format!("rules:\n{rules}");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let frontends: Vec<Box<dyn LanguageFrontend>> = vec![
        Box::new(lang_java::JavaFrontend),
        Box::new(lang_rust::RustFrontend),
        Box::new(lang_typescript::TypeScriptFrontend),
    ];
    let options = CheckOptions {
        project_root: dir.path().to_path_buf(),
        config_path: None,
        format: OutputFormat::Text,
        scip_indexes: Vec::new(),
    };
    let report = CheckFacade::new(frontends).check(&options).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let mut found: Vec<String> = report
        .findings
        .iter()
        .map(|it| {
            let file = it.file.as_ref().unwrap().to_str().unwrap();
            let line = it.line.map_or(String::new(), |line| format!(":{line}"));
            format!("{} {}{line}", it.rule_id, file.replace('\\', "/"))
        })
        .collect();
    found.sort();
    found
}

/// What the package rules report when `api` and `domain` import each other on
/// these lines, and `domain` uses a mock library one line below.
fn package_findings(api: (&str, u32), domain: (&str, u32)) -> Vec<String> {
    let ((api, api_line), (domain, line)) = (api, domain);
    vec![
        format!("forbidden_dependencies {domain}:{line}"),
        format!("forbidden_dependencies {domain}:{}", line + 1),
        format!("max_package_fan_out {api}"),
        format!("max_package_fan_out {domain}"),
        format!("no_package_cycles {api}:{api_line}"),
        format!("package_dependency_direction {domain}:{line}"),
    ]
}

const JAVA_API: (&str, &str) = (
    "src/main/java/api/Api.java",
    "package api;\nimport domain.Order;\npublic class Api {}\n",
);
const JAVA_ORDER: (&str, &str) = (
    "src/main/java/domain/Order.java",
    "package domain;\npublic class Order {}\n",
);
const JAVA_IMPORTS: &str =
    "package domain;\nimport api.Api;\nimport org.mockito.Mock;\nclass OrderTest {}\n";

#[test]
fn a_java_test_file_does_not_speak_for_its_package() {
    let test = ("src/test/java/domain/OrderTest.java", JAVA_IMPORTS);
    let found = findings(PACKAGES, &[JAVA_API, JAVA_ORDER, test]);
    assert_eq!(found, ["max_package_fan_out src/main/java/api/Api.java"]);

    let production = ("src/main/java/domain/Bad.java", JAVA_IMPORTS);
    let found = findings(PACKAGES, &[JAVA_API, JAVA_ORDER, production]);
    let expected = package_findings((JAVA_API.0, 2), (production.0, 2));
    assert_eq!(found, expected);
}

#[test]
fn the_direction_and_forbidden_rules_can_check_tests() {
    let rules = "  package_dependency_direction: {skip_tests: false, may_depend_on: {domain: []}}
  forbidden_dependencies: {skip_tests: false, forbidden: [{from: domain, to: api}, {from: \"**\", external: org.mockito}]}
";
    let test = ("src/test/java/domain/OrderTest.java", JAVA_IMPORTS);
    let found = findings(rules, &[JAVA_API, JAVA_ORDER, test]);
    let expected = [
        "forbidden_dependencies src/test/java/domain/OrderTest.java:2",
        "forbidden_dependencies src/test/java/domain/OrderTest.java:3",
        "package_dependency_direction src/test/java/domain/OrderTest.java:2",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_typescript_test_file_does_not_speak_for_its_directory() {
    let api = ("src/api/api.ts", "import { o } from '../domain/order';\n");
    let order = ("src/domain/order.ts", "export const o = 1;\n");
    let imports = "import { a } from '../api/api';\nimport { m } from 'ts-mockito';\n";
    let test = ("src/domain/order.test.ts", imports);
    let found = findings(PACKAGES, &[api, order, test]);
    assert_eq!(found, ["max_package_fan_out src/api/api.ts"]);

    let production = ("src/domain/order.ts", imports);
    let expected = package_findings((api.0, 1), (production.0, 1));
    assert_eq!(findings(PACKAGES, &[api, production]), expected);
}

#[test]
fn a_gated_rust_import_does_not_speak_for_its_module() {
    let lib = ("src/lib.rs", "");
    let manifest = (
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    let api = ("src/api.rs", "use crate::domain::Order;\n");
    let gated = (
        "src/domain.rs",
        "#[cfg(test)]\nuse crate::api::Api;\n#[cfg(test)]\nuse mockall::mock;\npub struct Order;\n",
    );
    let found = findings(PACKAGES, &[manifest, lib, api, gated]);
    assert_eq!(found, ["max_package_fan_out src/api.rs"]);

    let production = (
        "src/domain.rs",
        "use crate::api::Api;\nuse mockall::mock;\npub struct Order;\n",
    );
    let expected = package_findings((api.0, 1), (production.0, 1));
    assert_eq!(
        findings(PACKAGES, &[manifest, lib, api, production]),
        expected
    );
}

/// Findings of `no_production_depends_on_test` in a crate with these files.
fn in_crate(files: Files<'_>) -> Vec<String> {
    let manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
    let files: Vec<_> = [("Cargo.toml", manifest)]
        .iter()
        .chain(files)
        .copied()
        .collect();
    findings(TEST_TARGETS, &files)
}

#[test]
fn a_gated_rust_module_may_use_tests() {
    let support = ("src/tests/support.rs", "pub fn order() {}\n");
    let tests = ("src/tests/mod.rs", "pub mod support;\n");
    let cases: &[(&str, Files<'_>)] = &[
        (
            "a gated mod",
            &[("src/lib.rs", "#[cfg(test)]\nmod tests;\n"), tests],
        ),
        (
            "a gate with more conditions",
            &[
                (
                    "src/lib.rs",
                    "#[cfg(all(test, feature = \"std\", not(miri)))]\nmod tests;\n",
                ),
                tests,
            ],
        ),
        (
            "an inline module",
            &[
                (
                    "src/lib.rs",
                    "#[cfg(test)]\nmod tests;\nmod shop;\n",
                ),
                tests,
                (
                    "src/shop.rs",
                    "#[cfg(test)]\nmod checks {\n    use crate::tests::support;\n    fn run() { crate::tests::support::order(); }\n}\n",
                ),
            ],
        ),
        (
            "a file that is only called tests",
            &[
                ("src/lib.rs", "#[cfg(test)]\nmod tests;\n"),
                ("src/tests.rs", "mod support;\n"),
            ],
        ),
        (
            "files below a gated mod",
            &[
                (
                    "src/lib.rs",
                    "#[cfg(test)]\nmod tests;\n#[cfg(test)]\nmod fakes;\n",
                ),
                tests,
                ("src/fakes.rs", "mod deep;\n"),
                ("src/fakes/deep.rs", "use crate::tests::support;\n"),
            ],
        ),
    ];
    for (name, files) in cases {
        let files: Vec<_> = files.iter().chain(&[support]).copied().collect();
        let found = in_crate(&files);
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

#[test]
fn rust_production_code_may_not_use_tests() {
    let tests = ("src/tests/mod.rs", "pub fn order() {}\n");
    let cases: &[(&str, &str, &[u32])] = &[
        ("no gate", "mod tests;\n", &[1]),
        (
            "a gate that other builds pass",
            "#[cfg(any(test, feature = \"mocks\"))]\nmod tests;\n",
            &[2],
        ),
        (
            "code beside a gated item",
            "#[cfg(test)]\nmod tests;\nuse tests::order;\nfn run() { crate::tests::order(); }\n",
            &[3, 4],
        ),
        (
            "a gate against tests",
            "#[cfg(test)]\nmod tests;\n#[cfg(not(test))]\nuse tests::order;\n",
            &[4],
        ),
    ];
    for (name, lib, lines) in cases {
        let expected: Vec<String> = lines
            .iter()
            .map(|line| format!("no_production_depends_on_test src/lib.rs:{line}"))
            .collect();
        assert_eq!(in_crate(&[("src/lib.rs", lib), tests]), expected, "{name}");
    }
}
