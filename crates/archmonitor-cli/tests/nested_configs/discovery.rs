//! Which nested configs and files count, and what the report says about them.

use crate::harness::{Project, ROOT};

#[test]
fn a_nested_exclude_adds_to_the_one_of_the_root() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "exclude: ['**/legacy/db/**']\nrules: {max_types_per_file: 1}\n",
        ),
        (
            "modules/billing/archmonitor.yaml",
            "exclude: [api]\nexclude_from: more.exclude\n",
        ),
        ("modules/billing/more.exclude", "db/foreign.py\nvendor\n"),
        ("modules/billing/vendor/archmonitor.yaml", "not a config"),
        ("modules/billing/build/kept.py", "x = 1\n"),
    ]);
    let report = project.check("", &[]);
    assert_eq!(
        report.findings(),
        ["warn max_types_per_file modules/legacy/api/web.py"]
    );
    // db/__init__.py, db/repo.py, and build/kept.py of billing, and two of legacy.
    // The default excludes, such as `build`, do not apply to a nested config.
    assert_eq!(report.files_checked(), 5);
}

#[test]
fn an_empty_nested_exclude_keeps_the_one_of_the_root() {
    let files = [
        ("modules/billing/build/gen.py", "x = 1\n"),
        ("modules/legacy/build/gen.py", "x = 1\n"),
    ];
    let checked = |root: &str, nested: &str| {
        let configs = [
            ("archmonitor.yaml", root),
            ("modules/billing/archmonitor.yaml", nested),
        ];
        let project = Project::new(&[&files[..], &configs[..]].concat());
        project.check("", &[]).files_checked()
    };
    // Nine files without the two in `build`, which is a default exclude.
    assert_eq!(checked("", "exclude: []\n"), 9);
    assert_eq!(checked("", "exclude: [db]\n"), 6);
    assert_eq!(checked("exclude: []\n", "exclude: []\n"), 11);
    assert_eq!(checked("exclude: []\n", "exclude: [build]\n"), 10);
}

#[test]
fn excluded_and_ignored_configs_do_not_apply() {
    let strict = (
        "modules/billing/archmonitor.yaml",
        "rules: {max_types_per_file: 1}\n",
    );
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "exclude: ['**/archmonitor.yaml']\nrules: {max_types_per_file: 5}\n",
        ),
        strict,
    ]);
    assert!(project.check("", &[]).findings().is_empty());

    let project = Project::new(&[
        ROOT,
        strict,
        (".gitignore", "/modules/*/archmonitor.yaml\n"),
    ]);
    assert!(project.check("", &[]).findings().is_empty());
}

#[test]
fn a_config_above_a_source_root_counts() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "roots: [modules/billing/api, ./modules/legacy/api]\nrules: {max_types_per_file: 5}\n",
        ),
        (
            "modules/billing/archmonitor.yaml",
            "rules: {max_types_per_file: 1}\n",
        ),
        (
            "modules/legacy/api/archmonitor.yml",
            "rules: {max_types_per_file: 1}\n",
        ),
    ]);
    assert_eq!(
        project.check("", &[]).findings(),
        [
            "warn max_types_per_file modules/billing/api/web.py",
            "warn max_types_per_file modules/legacy/api/web.py",
        ]
    );
}

#[test]
fn a_config_above_the_project_does_not_apply() {
    let strict = "rules: {max_types_per_file: 1}\n";
    let project = Project::new(&[
        (".git/HEAD", ""),
        ("archmonitor.yaml", strict),
        ("modules/archmonitor.yaml", strict),
        (
            "modules/billing/archmonitor.yaml",
            "roots: [., ../legacy]\nrules: {max_types_per_file: 5}\n",
        ),
    ]);
    let report = project.check("modules/billing", &[]);
    assert_eq!(report.files_checked(), 9);
    assert!(report.findings().is_empty(), "{:?}", report.findings());
}

#[test]
fn an_explicit_config_replaces_only_the_root_config() {
    let project = Project::new(&[
        ROOT,
        (
            "strict.yaml",
            "severity: error\nrules: {max_types_per_file: 1}\n",
        ),
        (
            "modules/billing/archmonitor.yaml",
            "rules: {max_types_per_file: 5}\n",
        ),
    ]);
    assert_eq!(
        project.check("", &["--config", "strict.yaml"]).findings(),
        ["error max_types_per_file modules/legacy/api/web.py"]
    );
    let billing = project.check("", &["--config", "modules/billing/archmonitor.yaml"]);
    assert_eq!(billing.notes(), [""; 0]);
    assert_eq!(billing.files_checked(), 9);
}

#[test]
fn errors_and_notes_name_the_nested_config() {
    let nested = |config: &str| Project::new(&[ROOT, ("modules/billing/archmonitor.yaml", config)]);
    let error = nested("rules: {max_types_per_fil: 1}\n").error();
    assert!(error.contains("billing/archmonitor.yaml"), "{error}");
    assert!(
        error.contains("did you mean 'max_types_per_file'?"),
        "{error}"
    );

    let project = nested(
        "roots: [src]
respect_gitignore: false
rules: {package_dependency_direction: {layers: [api, dv]}}
overrides:
  - {languages: [cobol], paths: [modules/billing/api], rules: {max_package_width: 3}}
",
    );
    project.write("modules/billing/archmonitor.toml", "");
    let report = project.check("", &[]);
    let whole_project =
        "applies to the whole project, so only the config of the project root can set it";
    let in_nested = |note: &str| format!("modules/billing/archmonitor.yaml: {note}");
    let notes: Vec<String> = report
        .notes()
        .iter()
        .map(|note| note.replace('\\', "/"))
        .collect();
    assert!(notes[0].starts_with("ignored TOML config "), "{notes:?}");
    assert!(notes[0].contains("billing/archmonitor.toml"), "{notes:?}");
    assert_eq!(
        notes[1..],
        [
            in_nested(&format!("'roots' {whole_project}")),
            in_nested(&format!("'respect_gitignore' {whole_project}")),
            in_nested(
                "override names language 'cobol', which no built-in frontend or plugin provides"
            ),
            in_nested("'modules/billing/api' in overrides[0].paths matches no file"),
            in_nested("'dv' in rules.package_dependency_direction matches no package"),
        ]
    );
}

#[test]
fn a_rule_can_be_on_in_a_nested_config_only() {
    let project = Project::new(&[
        ("archmonitor.yaml", ""),
        (
            "modules/billing/archmonitor.yaml",
            "rules: {max_types_per_file: 1}\n",
        ),
        (
            "modules/billing/api/web.py",
            "# archmonitor:ignore-file max_types_per_file -- both belong together\nclass A: pass\n",
        ),
    ]);
    let report = project.check("", &[]);
    assert_eq!(
        report.notes(),
        ["archmonitor:ignore at modules/billing/api/web.py:1 matches no finding"]
    );
}
