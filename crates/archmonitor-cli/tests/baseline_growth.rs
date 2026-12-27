//! How far a finding of the baseline may get worse.

#[path = "baseline_growth/improved.rs"]
mod improved;

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const BASELINE: &str = "archmonitor.baseline.json";

struct Project(TempDir);

impl Project {
    fn new(settings: &str) -> Self {
        let project = Self(TempDir::new().unwrap());
        project.configure(settings);
        project
    }

    fn configure(&self, settings: &str) {
        let config = format!(
            "version: 1\nroots: [src]\nseverity: error\nrules:\n  max_function_lines: 10\n{settings}"
        );
        self.write("archmonitor.yaml", &config);
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// One function named `load` for each number of lines.
    fn functions(&self, lines: &[usize]) {
        let function = |lines: &usize| format!("def load():\n{}", "    x = 1\n".repeat(lines - 1));
        self.write("src/a.py", &lines.iter().map(function).collect::<String>());
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        cargo_bin_cmd!("archmonitor")
            .current_dir(self.0.path())
            .args(args)
            .assert()
    }
}

#[test]
fn an_accepted_finding_may_get_a_tenth_worse() {
    let project = Project::new("");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    project.functions(&[110]);
    project.run(&["check"]).success();
    project.functions(&[111]);
    project.run(&["check"]).code(1).stdout(
        contains("function load has 111 line(s); maximum is 10, and the baseline accepted 100")
            .and(contains("no longer occur").not()),
    );
}

#[test]
fn the_config_sets_the_allowance() {
    let project = Project::new("baseline:\n  growth: 0\n");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    project.functions(&[101]);
    project.run(&["check"]).code(1);
    project.configure("baseline:\n  growth: 50\n");
    project.functions(&[150]);
    project.run(&["check"]).success();
    project.configure("baseline:\n  growth: any\n");
    project.functions(&[900]);
    project.run(&["check"]).success();
}

#[test]
fn functions_that_share_a_name_are_held_to_their_own_values() {
    let project = Project::new("");
    project.functions(&[20, 200]);
    project.run(&["baseline"]).success();
    // Order does not matter, and the small one may not grow into the large one.
    project.functions(&[200, 20]);
    project.run(&["check"]).success();
    project.functions(&[190, 200]);
    project.run(&["check"]).code(1).stdout(contains(
        "src/a.py:1 function load has 190 line(s); maximum is 10, and the baseline accepted 20",
    ));
    project.functions(&[20, 200, 20]);
    project.run(&["check"]).code(1).stdout(
        contains("function load has 20 line(s); maximum is 10\n").and(contains("\n1 error(s)")),
    );
}

/// A method `run` for each class, with its number of lines.
fn classes(lines: &[(&str, usize)]) -> String {
    let class = |(name, lines): &(&str, usize)| {
        let body = "        x = 1\n".repeat(lines - 1);
        format!("class {name}:\n    def run(self):\n{body}")
    };
    lines.iter().map(class).collect()
}

#[test]
fn a_method_may_not_grow_into_the_record_of_another_class() {
    let project = Project::new("");
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200)]));
    project.run(&["baseline"]).success();
    for b in [None, Some(("B", 8))] {
        let lines: Vec<_> = [("A", 190)].into_iter().chain(b).collect();
        project.write("src/a.py", &classes(&lines));
        project.run(&["check"]).code(1).stdout(contains(
            "has 190 line(s); maximum is 10, and the baseline accepted 20",
        ));
    }
    // The report names the method that grew.
    project.write("src/a.py", &classes(&[("A", 23), ("B", 200)]));
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("src/a.py:2 function run has 23 line(s)").and(contains("1 error(s)")));
}

#[test]
fn a_renamed_class_keeps_its_findings() {
    let project = Project::new("");
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200)]));
    project.run(&["baseline"]).success();
    project.write("src/a.py", &classes(&[("C", 200), ("D", 20)]));
    project.run(&["check"]).success();
    project.write("src/a.py", &classes(&[("A", 20), ("D", 300)]));
    project.run(&["check"]).code(1);
}

#[test]
fn a_baseline_without_classes_still_accepts_methods() {
    let project = Project::new("");
    project.write(
        BASELINE,
        r##"{"version": 1, "findings": [{"rule": "max_function_lines", "file": "src/a.py",
            "message": "function run has # line(s); maximum is #", "count": 2}]}"##,
    );
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200)]));
    project.run(&["check"]).success();
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200), ("C", 20)]));
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("1 error(s)"));
}

#[test]
fn writing_the_baseline_again_does_not_start_the_allowance_over() {
    let project = Project::new("");
    let write = |lines: usize| project.write("src/a.py", &classes(&[("A", lines)]));
    write(100);
    project.write("src/b.py", &classes(&[("B", 50)]));
    project.run(&["baseline"]).success();
    write(110);
    project.write("src/b.py", "");
    project
        .run(&["baseline"])
        .success()
        .stdout(contains("Kept the earlier value of 1 finding(s)"));
    project.run(&["check"]).success();
    write(111);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("accepted 100"));
    // Beyond the allowance, writing the baseline is a decision.
    project.run(&["baseline"]).success();
    write(122);
    project.run(&["check"]).success();
    // An improvement is recorded.
    write(60);
    project.run(&["baseline"]).success();
    write(100);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("accepted 60"));
}

#[test]
fn a_contract_may_not_lose_its_implementations() {
    let project = Project::new("");
    let config =
        "version: 1\nroots: [src]\nseverity: error\nrules:\n  min_interface_implementations: 2\n";
    project.write("archmonitor.yaml", config);
    let port = "from abc import ABC, abstractmethod\n\nclass Port(ABC):\n    @abstractmethod\n    def go(self): ...\n";
    project.write(
        "src/a.py",
        &format!("{port}\nclass Impl(Port):\n    def go(self): ...\n"),
    );
    project.run(&["baseline"]).success();
    project.run(&["check"]).success();
    project.write("src/a.py", port);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("minimum is 2, and the baseline accepted 1"));
}

#[test]
fn a_baseline_without_values_accepts_as_before_and_says_so() {
    let project = Project::new("");
    project.write(
        BASELINE,
        r#"{"version": 1, "findings": [{"rule": "max_function_lines", "file": "src/a.py",
            "message": "function load has # line(s); maximum is #", "count": 1}]}"#,
    );
    project.functions(&[500]);
    project
        .run(&["check"])
        .success()
        .stdout(contains("1 baseline finding(s) have no recorded value"));
    project.run(&["baseline"]).success();
    project
        .run(&["check"])
        .success()
        .stdout(contains("no recorded value").not());
}

#[test]
fn an_allowance_that_is_no_percentage_is_a_config_error() {
    for value in ["-1", "10%", "none", "1.5"] {
        let project = Project::new(&format!("baseline:\n  growth: {value}\n"));
        project.functions(&[5]);
        project
            .run(&["check"])
            .code(2)
            .stderr(contains("a percentage as a whole number"));
    }
}

#[test]
fn the_toml_config_has_the_same_setting() {
    let project = Project::new("");
    fs::remove_file(project.0.path().join("archmonitor.yaml")).unwrap();
    let config = "version = 1\nroots = [\"src\"]\nseverity = \"error\"\n\n[rules]\nmax_function_lines = 10\n\n[baseline]\ngrowth = \"any\"\n";
    project.write("archmonitor.toml", config);
    project.functions(&[20]);
    project.run(&["baseline"]).success();
    project.functions(&[200]);
    project.run(&["check"]).success();
}

#[test]
fn a_nested_config_cannot_loosen_the_baseline() {
    let project = Project::new("");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    project.write("src/archmonitor.yaml", "baseline:\n  growth: any\n");
    project.functions(&[200]);
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("'baseline' applies to the whole project"));
}

#[test]
fn an_accepted_path_may_change_its_route() {
    let project = Project::new(
        "  forbidden_dependencies:\n    forbidden: [{ from: domain, to: infra, indirect: true }]\n",
    );
    project.write("src/domain/b.py", "import shared.x\n");
    project.write("src/shared/x.py", "import infra.y\n");
    project.write("src/infra/y.py", "");
    project.run(&["check"]).code(1);
    project.run(&["baseline"]).success();
    project.write("src/domain/a.py", "import shared.x\n");
    project.run(&["check"]).success();
}

#[test]
fn a_baseline_without_a_limit_on_growth_records_what_it_finds() {
    let project = Project::new("baseline:\n  growth: any\n");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    project.functions(&[900]);
    let renewed = project.run(&["baseline"]).success();
    renewed.stdout(contains("Kept the earlier").not());
    project.configure("baseline:\n  growth: 10\n");
    project.run(&["check"]).success();
}

#[test]
fn a_baseline_is_not_read_by_versions_that_do_not_know_scopes() {
    let project = Project::new("");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    let text = fs::read_to_string(project.0.path().join(BASELINE)).unwrap();
    assert!(text.contains("\"version\": 2"), "{text}");
}

/// JavaScript callbacks with their label and how many lines they have.
fn callbacks(suite: &str, tests: &[(&str, usize)]) -> String {
    let test = |(label, lines): &(&str, usize)| {
        format!(
            "  it('{label}', () => {{\n{}  }});\n",
            "    x();\n".repeat(lines - 2)
        )
    };
    let tests: String = tests.iter().map(test).collect();
    format!("describe('{suite}', () => {{\n{tests}}});\n")
}

#[test]
fn a_new_label_for_one_of_two_callbacks_is_no_new_finding() {
    let project = Project::new("");
    let suite = |second| callbacks("shop", &[("adds", 15), (second, 40)]);
    project.write("src/a.js", &suite("adds"));
    project.run(&["baseline"]).success();
    project.write("src/a.js", &suite("adds more"));
    project.run(&["check"]).success();
}

#[test]
fn a_callback_in_a_renamed_suite_is_held_to_its_own_value() {
    let project = Project::new("");
    project.write("src/a.js", &callbacks("shop", &[("a", 15), ("b", 40)]));
    project.run(&["baseline"]).success();
    project.write("src/a.js", &callbacks("cart", &[("a", 35), ("b", 20)]));
    let check = || project.run(&["check"]).code(1);
    let message = || contains("has 35 line(s)").and(contains("the baseline accepted 15"));
    check().stdout(message());
    // The record of a function that is gone does not cover for it.
    project.write("src/a.js", &callbacks("cart", &[("a", 35)]));
    check().stdout(message());
}

#[test]
fn a_dot_in_a_label_does_not_split_it() {
    let project = Project::new("");
    for (first, second) in [
        ("parses a.json", "parses b.json"),
        ("GET /v1.0/users", "GET /v2.0/users"),
        ("1) a.json", "2) b.json"),
        ("calls api.get()", "calls cache.get()"),
    ] {
        project.write("src/a.js", &callbacks("shop", &[(first, 15), (second, 40)]));
        fs::remove_file(project.0.path().join(BASELINE)).ok();
        project.run(&["baseline"]).success();
        project.write("src/a.js", &callbacks("cart", &[(first, 35)]));
        let check = project.run(&["check"]).code(1);
        check.stdout(contains("the baseline accepted 15"));
    }
}

#[test]
fn a_method_of_one_interface_does_not_use_the_record_of_another() {
    let project = Project::new("");
    let shop = |namespace: &str, methods: &[(&str, usize)]| {
        let method = |(name, lines): &(&str, usize)| {
            let body = "    X();\n".repeat(lines - 2);
            format!("  void {name}.Dispose() {{\n{body}  }}\n")
        };
        let methods: String = methods.iter().map(method).collect();
        format!("namespace {namespace} {{\nclass Shop : IA, IB {{\n{methods}}}\n}}\n")
    };
    project.write("src/Shop.cs", &shop("A", &[("IA", 20), ("IB", 200)]));
    project.run(&["baseline"]).success();
    project.write("src/Shop.cs", &shop("B", &[("IA", 190)]));
    let check = project.run(&["check"]).code(1);
    check.stdout(contains("the baseline accepted 20"));
}

#[test]
fn when_two_classes_are_renamed_the_one_that_grew_is_named() {
    let project = Project::new("");
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200)]));
    project.run(&["baseline"]).success();
    project.write("src/a.py", &classes(&[("C", 30), ("D", 200)]));
    let check = project.run(&["check"]).code(1);
    check.stdout(contains("has 30 line(s)").and(contains("1 error(s)")));
}

#[test]
fn values_in_any_order_accept_the_same() {
    let project = Project::new("");
    project.functions(&[100, 104, 121]);
    project.run(&["baseline"]).success();
    let path = project.0.path().join(BASELINE);
    let mut baseline: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    baseline["findings"][0]["values"] = serde_json::json!([121, 100, 104]);
    project.write(BASELINE, &baseline.to_string());
    project.functions(&[111, 104, 104]);
    project.run(&["check"]).success();
}

#[test]
fn a_baseline_of_a_development_version_is_refused() {
    let project = Project::new("");
    project.functions(&[100]);
    project.run(&["baseline"]).success();
    let path = project.0.path().join(BASELINE);
    let text = fs::read_to_string(&path).unwrap();
    project.write(BASELINE, &text.replace("\"version\": 2", "\"version\": 1"));
    let message = contains("a development version wrote it");
    project.run(&["check"]).code(2).stderr(message);
}
