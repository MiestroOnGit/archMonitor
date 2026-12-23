//! Which rules apply where, and what their paths mean.

use crate::harness::{Project, ROOT};

#[test]
fn a_nested_config_applies_to_its_directory_only() {
    let project = Project::new(&[
        ROOT,
        (
            "modules/billing/archmonitor.yaml",
            "rules: {max_types_per_file: 1}\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        ["error max_types_per_file modules/billing/api/web.py"],
        "the severity comes from the root config"
    );
}

#[test]
fn modules_can_have_opposite_layers() {
    let layers =
        |order: &str| format!("rules: {{package_dependency_direction: {{layers: [{order}]}}}}\n");
    let project = Project::new(&[
        ROOT,
        ("modules/billing/archmonitor.yaml", &layers("api, db")),
        ("modules/legacy/archmonitor.yaml", &layers("db, api")),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        [
            "error package_dependency_direction modules/billing/db/foreign.py",
            "error package_dependency_direction modules/billing/db/repo.py",
        ]
    );
}

/// `services/api` holds a package named `db`. Seen from the project root, that
/// package lies in a directory named `api` too.
#[test]
fn the_name_of_the_module_is_not_a_layer() {
    let config = "rules:
  package_dependency_direction: {layers: [db, service, api]}
  forbidden_dependencies: {forbidden: [{from: api, to: db}]}
";
    let project = Project::new(&[
        ROOT,
        ("services/api/archmonitor.yaml", config),
        ("services/api/app/service/__init__.py", ""),
        (
            "services/api/app/service/orders.py",
            "from ..db import store\n",
        ),
        ("services/api/app/db/__init__.py", ""),
        ("services/api/app/db/store.py", "x = 1\n"),
        ("services/api/app/api/__init__.py", ""),
        (
            "services/api/app/api/web.py",
            "from ..service import orders\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        [
            "error package_dependency_direction services/api/app/api/web.py",
            "error package_dependency_direction services/api/app/service/orders.py",
        ]
    );
    let alone = project.check("services/api", &[]).findings();
    assert_eq!(
        alone,
        [
            "warn package_dependency_direction app/api/web.py",
            "warn package_dependency_direction app/service/orders.py",
        ],
        "a check inside the module finds the same"
    );
}

/// Java names its packages apart from their directories.
#[test]
fn the_name_of_the_module_is_not_a_layer_in_java() {
    let project = Project::new(&[
        ROOT,
        (
            "api/archmonitor.yaml",
            "rules: {package_dependency_direction: {layers: [db, service]}, \
             forbidden_dependencies: {forbidden: [{from: api, to: db}]}}\n",
        ),
        (
            "api/src/main/java/com/acme/db/Store.java",
            "package com.acme.db; public class Store {}\n",
        ),
        (
            "api/src/main/java/com/acme/service/Orders.java",
            "package com.acme.service; import com.acme.db.Store; class Orders { Store store; }\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        ["error package_dependency_direction api/src/main/java/com/acme/service/Orders.java"]
    );
}

#[test]
fn paths_are_relative_to_the_nested_config() {
    let forbid = |from: &str, to: &str| {
        let config = format!(
            "rules: {{forbidden_dependencies: {{forbidden: [{{from: '{from}', to: '{to}'}}]}}}}\n"
        );
        let project = Project::new(&[ROOT, ("modules/billing/archmonitor.yaml", &config)]);
        let report = project.check("", &[]);
        assert!(report.notes().is_empty(), "{:?}", report.notes());
        report.findings()
    };
    let (own, foreign) = (
        "error forbidden_dependencies modules/billing/db/repo.py",
        "error forbidden_dependencies modules/billing/db/foreign.py",
    );
    assert_eq!(forbid("db", "./api"), [foreign, own], "a plain name");
    assert_eq!(forbid("db/**", "api/**"), [own]);
    assert_eq!(forbid("**", "../legacy/**"), [foreign]);
}

#[test]
fn the_deepest_config_wins() {
    let limit = |max: u32| format!("rules: {{max_types_per_file: {max}}}\n");
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error
rules: {max_types_per_file: 5}
overrides:
  - {languages: [python], paths: [modules/billing/api], rules: {max_types_per_file: 9}}
",
        ),
        ("modules/archmonitor.yaml", &limit(1)),
        (
            "modules/legacy/archmonitor.toml",
            "[rules]\nmax_types_per_file = 2\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        ["error max_types_per_file modules/billing/api/web.py"]
    );
}

#[test]
fn a_nested_config_can_have_overrides_and_severity() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {max_types_per_file: 1, max_lines_per_file: 1}\n",
        ),
        (
            "modules/billing/archmonitor.yaml",
            "severity: warn
overrides:
  - {paths: [api], rules: {max_types_per_file: false}}
",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        [
            "error max_lines_per_file modules/legacy/api/web.py",
            "error max_types_per_file modules/legacy/api/web.py",
            "warn max_lines_per_file modules/billing/api/web.py",
        ]
    );
}

#[test]
fn rule_excludes_and_test_paths_are_relative_to_the_nested_config() {
    let project = Project::new(&[
        ROOT,
        (
            "modules/billing/archmonitor.yaml",
            "rules:
  max_types_per_file: {max: 1, exclude: [api/web.py]}
  no_production_depends_on_test: {test_paths: [api/**]}
",
        ),
        (
            "modules/legacy/archmonitor.yaml",
            "rules: {max_types_per_file: {max: 1, exclude: [modules/legacy/api]}}\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        [
            "error max_types_per_file modules/legacy/api/web.py",
            "error no_production_depends_on_test modules/billing/db/repo.py",
        ]
    );
}

#[test]
fn a_module_says_what_is_internal() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {no_internal_imports: true}\n",
        ),
        (
            "modules/legacy/archmonitor.yaml",
            "encapsulation: {internal_names: [api], public_entries: {python: [web.py]}}\n",
        ),
    ]);
    let findings = project.check("", &[]).findings();
    assert!(
        findings.contains(&"error no_internal_imports modules/billing/db/foreign.py".into()),
        "{findings:?}"
    );
}

/// The config of `billing` leaves `internal_names` out, in two ways.
#[test]
fn a_module_inherits_what_is_internal() {
    let import_in =
        |module: &str| format!("error no_internal_imports modules/{module}/app/main.ts");
    for nested in [
        "rules: {max_types_per_file: 5}\n",
        "encapsulation: {public_entries: {python: [web.py]}}\n",
    ] {
        let check = |names: &str, directory: &str| {
            let root = format!(
                "severity: error\nrules: {{no_internal_imports: true}}\nencapsulation: {{internal_names: {names}}}\n"
            );
            let project = Project::new(&[
                ("archmonitor.yaml", &root),
                ("modules/billing/archmonitor.yaml", nested),
            ]);
            for module in ["billing", "legacy"] {
                let file = |path: &str| format!("modules/{module}/{path}");
                project.write(
                    &file(&format!("{directory}/store.ts")),
                    "export const s = 1;\n",
                );
                let import =
                    format!("import {{ s }} from '../{directory}/store';\nexport const x = s;\n");
                project.write(&file("app/main.ts"), &import);
            }
            let mut found = project.check("", &[]).findings();
            found.retain(|finding| finding.ends_with("main.ts"));
            found
        };
        assert_eq!(
            check("[hidden]", "hidden"),
            [import_in("billing"), import_in("legacy")],
            "{nested}"
        );
        assert_eq!(check("[]", "internal"), [""; 0], "{nested}");
    }
}
