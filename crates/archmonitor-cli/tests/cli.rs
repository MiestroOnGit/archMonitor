use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn bin() -> assert_cmd::Command {
    cargo_bin_cmd!("archmonitor")
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

#[test]
fn help_lists_commands() {
    bin()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicates::str::contains("init"))
        .stdout(predicates::str::contains("check"))
        .stdout(predicates::str::contains("graph"))
        .stdout(predicates::str::contains("rules"))
        .stdout(predicates::str::contains("languages"));
}

#[test]
fn languages_lists_builtin_frontends() {
    bin()
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains("java"))
        .stdout(predicates::str::contains("typescript"))
        .stdout(predicates::str::contains("javascript"))
        .stdout(predicates::str::contains("python"))
        .stdout(predicates::str::contains("cpp"))
        .stdout(predicates::str::contains("rust"))
        .stdout(predicates::str::contains("csharp"))
        .stdout(predicates::str::contains("go\tgo\tbuilt-in"))
        .stdout(predicates::str::contains("kotlin\tkt\tbuilt-in"))
        .stdout(predicates::str::contains("cs"))
        .stdout(predicates::str::contains("stub"));
}

#[test]
fn rules_lists_every_builtin_rule() {
    let assert = bin().arg("rules").assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    for rule in [
        "min_interface_implementations",
        "max_package_width",
        "max_package_depth",
        "max_injected_dependencies",
        "package_dependency_direction",
        "no_file_cycles",
        "max_package_fan_in",
        "no_unresolved_project_imports",
        "independent_packages",
        "no_private_header_leaks",
        "no_go_blank_imports",
        "max_go_exported_types",
        "go_package_contents",
        "no_go_private_results",
        "no_base_uses_derived",
        "no_type_cycles",
        "go_interface_ownership",
        "no_package_cycles",
        "namespace_matches_folders",
        "max_package_fan_out",
        "no_internal_imports",
        "no_nested_types",
        "no_production_depends_on_test",
        "no_undeclared_dependencies",
        "no_relative_package_imports",
        "no_private_python_imports",
        "no_duplicate_rust_loads",
        "no_unreachable_files",
        "weakened_tests",
        "missed_edits",
        "protected_dependencies",
        "forbidden_dependencies",
        "no_duplicate_code",
        "no_unused_code",
        "max_types_per_package",
        "max_types_per_file",
        "max_lines_per_file",
        "max_function_lines",
        "max_nesting_depth",
        "max_cyclomatic_complexity",
    ] {
        assert!(stdout.contains(rule), "missing {rule} in {stdout}");
    }
}

#[test]
fn init_writes_config_and_exclude() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("pom.xml"), "<project/>");
    write(&dir.path().join("src/main/java/App.java"), "class App {}");

    bin()
        .current_dir(dir.path())
        .arg("init")
        .assert()
        .success()
        .stdout(predicates::str::contains("java"));

    let yaml = fs::read_to_string(dir.path().join("archmonitor.yaml")).unwrap();
    assert!(yaml.contains("severity: warn"));
    assert!(yaml.contains("  # no_nested_types:"));
    assert!(!yaml.contains("**/bin/**"));
    assert!(yaml.contains("**/obj/**"));
    assert!(dir.path().join("archmonitor.exclude").exists());
}

#[test]
fn init_detects_csharp_and_prints_dotnet_hint() {
    let dir = TempDir::new().unwrap();
    write(
        &dir.path().join("App.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\" />",
    );
    write(
        &dir.path().join("src/App.cs"),
        "namespace Demo; public class App {}",
    );

    bin()
        .current_dir(dir.path())
        .arg("init")
        .assert()
        .success()
        .stdout(predicates::str::contains("csharp"))
        .stdout(predicates::str::contains(
            ".NET: run `archmonitor check` once the CLI is on PATH.",
        ));
}

#[test]
fn init_writes_gradle_hook_and_no_hooks_skips_it() {
    let with_hooks = TempDir::new().unwrap();
    write(
        &with_hooks.path().join("build.gradle"),
        "plugins { id 'java' }\n",
    );
    write(
        &with_hooks.path().join("src/main/java/App.java"),
        "class App {}",
    );

    bin()
        .current_dir(with_hooks.path())
        .arg("init")
        .assert()
        .success();
    assert!(with_hooks.path().join("archmonitor.gradle").exists());

    let without_hooks = TempDir::new().unwrap();
    write(
        &without_hooks.path().join("build.gradle"),
        "plugins { id 'java' }\n",
    );
    write(
        &without_hooks.path().join("src/main/java/App.java"),
        "class App {}",
    );

    bin()
        .current_dir(without_hooks.path())
        .args(["init", "--no-hooks"])
        .assert()
        .success();
    assert!(!without_hooks.path().join("archmonitor.gradle").exists());
}

#[test]
fn cargo_archmonitor_runs_check() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rust/pass");
    cargo_bin_cmd!("cargo-archmonitor")
        .current_dir(fixture)
        .arg("archmonitor")
        .assert()
        .success();
}

#[test]
fn check_without_config_exits_2() {
    let dir = TempDir::new().unwrap();
    bin().current_dir(dir.path()).arg("check").assert().code(2);
}

#[test]
fn check_after_init_does_not_require_language_extractors() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("src/lib.rs"), "pub fn n() {}");
    write(
        &dir.path().join("Cargo.toml"),
        "[package]\nname='demo'\nversion='0.1.0'\n",
    );

    bin().current_dir(dir.path()).arg("init").assert().success();

    let output = bin()
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let code = output.status.code().unwrap_or(2);
    assert_eq!(
        code,
        0,
        "check failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("json report");
    assert!(value.get("findings").is_some());
}

#[test]
fn graph_prints_the_same_on_every_run() {
    let dir = TempDir::new().unwrap();
    let services: String = (0..40)
        .map(|n| format!("class Svc{n} {{ public: Svc{n}(Repo& r, Bus& b); }};\n"))
        .collect();
    write(&dir.path().join("archmonitor.yaml"), "roots: [src]\n");
    write(
        &dir.path().join("src/services.hpp"),
        &format!("class Repo;\nclass Bus;\n{services}"),
    );
    let graph = || {
        let run = bin()
            .current_dir(dir.path())
            .args(["graph", "--format", "json"])
            .output()
            .unwrap();
        String::from_utf8(run.stdout).unwrap()
    };
    let first = graph();
    assert_eq!(first.matches("\"site\": \"constructor\"").count(), 40);
    for _ in 0..3 {
        assert_eq!(graph(), first);
    }
}
