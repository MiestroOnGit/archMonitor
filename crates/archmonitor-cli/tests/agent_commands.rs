//! What coding agents ask before a change: `allows` and `rules --active`.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const RULES: &str = "\
version: 1
roots: [src]
severity: error
rules:
  max_function_lines: 10
  no_package_cycles: true
  no_internal_imports: true
  package_dependency_direction:
    layers: [api, domain, infra]
  forbidden_dependencies:
    forbidden:
      - { from: domain, external: django }
      - { from: tools, to: infra, indirect: true }
";

struct Project(TempDir);

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let project = Self(TempDir::new().unwrap());
        project.write("archmonitor.yaml", RULES);
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    }

    /// `api` uses `domain`, which uses `infra`.
    fn layered() -> Self {
        Self::new(&[
            ("src/api/a.py", "import domain.a\n"),
            ("src/domain/a.py", "import infra.a\n"),
            ("src/infra/a.py", ""),
            ("src/tools/a.py", ""),
        ])
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn run_in(&self, directory: &str, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path().join(directory));
        command.args(args).assert()
    }

    fn run(&self, args: &[&str]) -> Assert {
        self.run_in(".", args)
    }
}

#[test]
fn an_allowed_dependency_gets_a_yes() {
    let project = Project::layered();
    for (from, to) in [
        ("api", "infra"),
        ("src/api", "src/infra"),
        ("src/api/a.py", "infra"),
        ("src/api/new.py", "infra"),
        ("api", "domain"),
    ] {
        project
            .run(&["allows", from, to])
            .success()
            .stdout(contains("yes: src/api").and(contains(" may use src/")));
    }
}

#[test]
fn a_layer_rule_says_no() {
    let project = Project::layered();
    project.run(&["allows", "infra", "domain"]).code(1).stdout(
        contains("no: src/infra may not use src/domain\n")
            .and(contains(
                "error package_dependency_direction src/infra/a.py",
            ))
            .and(contains(
                "package src/infra may not depend on package src/domain",
            )),
    );
}

#[test]
fn a_new_cycle_says_no_and_names_no_line_for_the_new_import() {
    let project = Project::new(&[
        ("src/left/a.py", "import right.a\n"),
        ("src/right/a.py", ""),
    ]);
    project.run(&["allows", "right", "left"]).code(1).stdout(
        contains("error no_package_cycles")
            .and(contains("at src/right/a.py src/right depends on src/left"))
            .and(contains("4294967295").not()),
    );
    project.run(&["allows", "left", "right"]).success();
}

#[test]
fn an_import_that_breaks_a_rule_already_is_still_not_allowed() {
    let project = Project::new(&[("src/domain/a.py", "import api.a\n"), ("src/api/a.py", "")]);
    project.run(&["allows", "domain", "api"]).code(1);
}

#[test]
fn a_path_through_other_packages_says_no() {
    let project = Project::layered();
    project
        .run(&["allows", "tools", "domain"])
        .code(1)
        .stdout(contains("forbidden from reaching package src/infra"));
}

#[test]
fn an_internal_package_says_no() {
    let project = Project::new(&[
        ("src/api/a.py", ""),
        ("src/domain/internal/b.py", ""),
        ("src/domain/a.py", ""),
    ]);
    project
        .run(&["allows", "api", "src/domain/internal"])
        .code(1)
        .stdout(contains("no_internal_imports"));
    project
        .run(&["allows", "domain", "src/domain/internal"])
        .success();
}

#[test]
fn libraries_are_asked_about_with_a_flag() {
    let project = Project::layered();
    let ask = |from: &str| project.run(&["allows", from, "--external", "django.db"]);
    ask("api").success();
    ask("domain")
        .code(1)
        .stdout(contains("no: src/domain may not use django.db").and(contains("external django")));
    project.run(&["allows", "domain"]).code(2);
}

#[test]
fn a_package_that_does_not_exist_yet_goes_by_its_path() {
    let project = Project::layered();
    project
        .run(&["allows", "src/domain/orders", "api"])
        .code(1)
        .stdout(contains("no: src/domain/orders may not use src/api"));
    project.run(&["allows", "domain", "src/api/forms"]).code(1);
    project
        .run(&["allows", "domain", "orders"])
        .code(2)
        .stderr(contains("no package or file is called 'orders'").and(contains("src/orders")));
    project
        .run(&["allows", "doma", "api"])
        .code(2)
        .stderr(contains("similar names are src/domain"));
}

#[test]
fn a_name_that_fits_several_packages_is_an_error() {
    let project = Project::new(&[("src/a/api/x.py", ""), ("src/b/api/x.py", "")]);
    project
        .run(&["allows", "api", "src/a"])
        .code(2)
        .stderr(contains("'api' can be src/a/api, src/b/api"));
}

#[test]
fn paths_can_be_relative_to_the_current_directory() {
    let project = Project::layered();
    project
        .run_in("src", &["allows", "infra/a.py", "domain"])
        .code(1)
        .stdout(contains("no: src/infra/a.py may not use src/domain"));
    project
        .run_in("src/infra", &["rules", "--active", "."])
        .success()
        .stdout(contains("src/infra (python)"));
}

#[test]
fn new_paths_can_be_relative_to_the_current_directory() {
    let project = Project::layered();
    let root = project.0.path().join("src/domain/new.py");
    let root = root.to_str().unwrap();
    for (directory, from) in [
        ("src/domain", "new.py"),
        ("src/domain", "./new.py"),
        ("src/api", "../domain/new.py"),
        ("src", "domain/new.py"),
        ("src", "src/domain/new.py"),
        ("src/api", root),
    ] {
        project
            .run_in(directory, &["allows", from, "api"])
            .code(1)
            .stdout(contains("no: src/domain/new.py may not use src/api\n"));
    }
    project
        .run_in("src/domain", &["allows", "orders/new", "api"])
        .code(1)
        .stdout(contains("no: src/domain/orders/new may not use src/api\n"));
    project
        .run_in("src/api", &["allows", "infra", "domain"])
        .code(1)
        .stdout(contains("no: src/infra may not use src/domain\n"));
    project
        .run_in("src/domain", &["rules", "--active", "new.py"])
        .success()
        .stdout(contains("src/domain/new.py (python)"));
}

#[test]
fn a_package_may_use_another_only_if_each_of_its_files_may() {
    let files = [("src/domain/b.py", ""), ("src/api/a.py", "")];
    let project = Project::new(&files);
    // The first file of the package is the one that the rule leaves out.
    project.write("src/domain/a.py", "");
    let excluded = RULES.replace(
        "    layers: [api, domain, infra]\n",
        "    layers: [api, domain, infra]\n    exclude: [src/domain/a.py]\n",
    );
    project.write("archmonitor.yaml", &excluded);
    project
        .run(&["allows", "domain", "api"])
        .code(1)
        .stdout(contains("error package_dependency_direction src/domain/b.py").count(1));
    project.run(&["allows", "src/domain/a.py", "api"]).success();
}

#[test]
fn files_that_the_config_calls_tests_do_not_answer_for_a_package() {
    let project = Project::new(&[
        ("src/domain/a_check.py", ""),
        ("src/domain/b.py", ""),
        ("src/checks/a_check.py", ""),
    ]);
    let rule = "  no_production_depends_on_test:\n    test_paths: ['**/*_check.py']\n";
    project.write("archmonitor.yaml", &format!("{RULES}{rule}"));
    project
        .run(&["allows", "domain", "src/checks/a_check.py"])
        .code(1)
        .stdout(contains("src/domain/b.py"));
}

#[test]
fn a_new_package_gets_the_name_that_its_language_would_give_it() {
    let java = Project::new(&[
        ("src/com/x/api/A.java", "package com.x.api;\nclass A {}\n"),
        (
            "src/com/x/domain/B.java",
            "package com.x.domain;\nclass B {}\n",
        ),
    ]);
    let no = |project: &Project, args: [&str; 2], message: &str| {
        let args = ["allows", args[0], args[1]];
        project.run(&args).code(1).stdout(contains(message));
    };
    let message = "package com.x.domain.orders may not depend on package com.x.api";
    no(&java, ["src/com/x/domain/orders", "api"], message);
    no(&java, ["src/com/x/domain/orders/New.java", "api"], message);

    let rust = Project::new(&[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "mod api;\nmod domain;\n"),
        ("src/api.rs", ""),
        ("src/domain/mod.rs", ""),
    ]);
    let message = "package shop::domain::orders may not depend on package shop::api";
    no(&rust, ["src/domain/orders.rs", "api"], message);
    no(&rust, ["src/domain/orders", "src/api.rs"], message);
    let message = "package shop::domain may not depend on package shop::api::forms";
    no(&rust, ["src/domain", "src/api/forms/mod.rs"], message);
}

#[test]
fn java_packages_go_by_name() {
    let project = Project::new(&[
        ("src/com/x/api/A.java", "package com.x.api;\nclass A {}\n"),
        (
            "src/com/x/domain/B.java",
            "package com.x.domain;\nclass B {}\n",
        ),
    ]);
    for (from, to) in [
        ("com.x.domain", "com.x.api"),
        ("domain", "api"),
        ("src/com/x/domain/B.java", "src/com/x/api/A.java"),
    ] {
        project.run(&["allows", from, to]).code(1).stdout(contains(
            "package com.x.domain may not depend on package com.x.api",
        ));
    }
}

#[test]
fn active_rules_show_what_is_on_and_how() {
    let project = Project::layered();
    let shown = contains("error max_function_lines: 10\n")
        .and(contains(
            "layers, each of which may use itself and those after it: api, domain, infra",
        ))
        .and(contains("domain may not use library django"))
        .and(contains(
            "tools may not use infra, also not through other packages",
        ))
        .and(contains("max_lines_per_file").not());
    project.run(&["rules", "--active"]).success().stdout(shown);
}

#[test]
fn active_rules_of_a_path_follow_overrides_and_nested_configs() {
    let project = Project::layered();
    let overrides =
        "overrides:\n  - paths: [src/api/**]\n    rules:\n      max_function_lines: 25\n";
    project.write("archmonitor.yaml", &format!("{RULES}{overrides}"));
    project.write(
        "src/domain/archmonitor.yaml",
        "version: 1\nrules:\n  no_package_cycles: false\n",
    );
    project
        .run(&["rules", "--active"])
        .success()
        .stdout(contains("Name a path"));
    project
        .run(&["rules", "--active", "src/api/a.py"])
        .success()
        .stdout(contains("max_function_lines: 25"));
    project
        .run(&["rules", "--active", "src/domain/new.py"])
        .success()
        .stdout(contains("max_function_lines: 10").and(contains("no_package_cycles").not()));
    project
        .run(&["rules", "--active", "docs"])
        .code(2)
        .stderr(contains("no source file is in docs"));
    project.run(&["rules", "src/api"]).code(2);
}

#[test]
fn active_rules_of_a_file_that_no_check_reads_are_an_error() {
    let project = Project::layered();
    project.write(
        "src/domain/archmonitor.yaml",
        "version: 1\nexclude: [drafts]\n",
    );
    project.write("src/api/build/old.py", "");
    for path in [
        "lib/new.py",
        "src/api/build/new.py",
        "src/api/build/old.py",
        "src/domain/drafts/new.py",
    ] {
        project
            .run(&["rules", "--active", path])
            .code(2)
            .stderr(contains(format!("no check reads {path}")));
    }
}
