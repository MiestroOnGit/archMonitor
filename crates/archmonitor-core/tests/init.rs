use archmonitor_core::{
    detect_languages, init_project, load_config, ConfigFormat, InitError, InitOptions, RawConfig,
    BUILTIN_RULE_IDS, CONFIG_FILES, SCHEMA_URL,
};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn init_in(dir: &TempDir) -> archmonitor_core::InitResult {
    init_project(&InitOptions {
        project_root: dir.path().to_path_buf(),
        add_hooks: false,
        format: ConfigFormat::Yaml,
    })
    .expect("init")
}

#[test]
fn detects_java_maven_project() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("pom.xml"), "<project/>");
    write(
        &dir.path().join("src/main/java/com/example/App.java"),
        "package com.example; class App {}",
    );
    assert_eq!(detect_languages(dir.path()), vec!["java".to_string()]);
}

#[test]
fn detects_csharp_from_source_and_project_files() {
    let from_source = TempDir::new().unwrap();
    write(
        &from_source.path().join("src/App.cs"),
        "namespace Demo; public class App {}",
    );
    assert_eq!(
        detect_languages(from_source.path()),
        vec!["csharp".to_string()]
    );

    let from_project = TempDir::new().unwrap();
    write(
        &from_project.path().join("App.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\" />",
    );
    assert_eq!(
        detect_languages(from_project.path()),
        vec!["csharp".to_string()]
    );

    let from_solution = TempDir::new().unwrap();
    write(
        &from_solution.path().join("App.sln"),
        "Microsoft Visual Studio Solution File",
    );
    assert_eq!(
        detect_languages(from_solution.path()),
        vec!["csharp".to_string()]
    );
}

#[test]
fn detects_polyglot_build_files_and_languages() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("pom.xml"), "<project/>");
    write(&dir.path().join("package.json"), "{}");
    write(&dir.path().join("tsconfig.json"), "{}");
    write(
        &dir.path().join("frontend/src/app.ts"),
        "export const n = 1;",
    );
    write(&dir.path().join("CMakeLists.txt"), "project(demo)");
    write(&dir.path().join("native/lib.cpp"), "int n = 1;");
    write(&dir.path().join("Cargo.toml"), "[package]\nname='demo'\n");
    write(&dir.path().join("src/lib.rs"), "pub fn n() {}");
    write(&dir.path().join("MODULE.bazel"), "module(name='demo')");

    let languages = detect_languages(dir.path());
    assert!(languages.contains(&"java".into()));
    assert!(languages.contains(&"typescript".into()));
    assert!(languages.contains(&"cpp".into()));
    assert!(languages.contains(&"rust".into()));
}

const RULES: &[&str] = &[
    "min_interface_implementations",
    "max_package_width",
    "max_package_depth",
    "max_injected_dependencies",
    "package_dependency_direction",
    "no_package_cycles",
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
    "forbidden_dependencies",
    "no_duplicate_code",
    "no_unused_code",
    "max_types_per_package",
    "max_types_per_file",
    "max_lines_per_file",
    "max_function_lines",
    "max_nesting_depth",
    "max_cyclomatic_complexity",
];

#[test]
fn init_writes_commented_config_with_warn_defaults() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("pom.xml"), "<project/>");
    write(&dir.path().join("src/main/java/App.java"), "class App {}");

    let result = init_in(&dir);
    assert_eq!(result.detected_languages, vec!["java".to_string()]);
    let mut build_files = result.detected_build_files.iter();
    assert!(build_files.any(|name| name == "pom.xml"));

    let yaml = fs::read_to_string(dir.path().join("archmonitor.yaml")).unwrap();
    let exclude = fs::read_to_string(dir.path().join("archmonitor.exclude")).unwrap();

    assert!(yaml.contains("# Detected languages: java"));
    assert!(yaml.contains("# Detected build files: pom.xml"));
    assert!(yaml.contains("severity: warn"));
    assert!(!yaml.contains("**/bin/**"));
    assert!(yaml.contains("**/obj/**"));
    assert!(yaml.contains("max_package_width: 20"));
    assert!(yaml.contains("max_package_depth: 8"));
    assert!(yaml.contains("max_injected_dependencies: 8"));
    assert!(yaml.contains("min: 1"));
    assert!(yaml.contains("no_package_cycles: true"));

    for rule in RULES {
        assert!(yaml.contains(rule), "missing rule {rule} in\n{yaml}");
    }

    assert!(yaml.contains("  max_package_width: 20"));
    assert!(yaml.contains("  no_package_cycles: true"));
    assert!(yaml.contains("  # no_internal_imports: true"));
    assert!(yaml.contains("  # no_nested_types:"));
    assert!(yaml.contains("  # max_package_fan_out: 12"));
    assert!(yaml.contains("  # no_production_depends_on_test: true"));
    assert!(yaml.contains("  # weakened_tests: true"));
    assert!(yaml.contains("  # missed_edits: true"));
    assert!(yaml.contains("  # forbidden_dependencies:"));
    assert!(yaml.contains("  # no_duplicate_code:"));
    assert!(yaml.contains("  # no_unused_code: true"));
    assert!(yaml.contains("  # max_types_per_package: 12"));
    assert!(yaml.contains("  # max_types_per_file: 8"));
    assert!(yaml.contains("  # max_lines_per_file: 400"));
    assert!(yaml.contains("  # max_function_lines: 80"));
    assert!(yaml.contains("  # max_nesting_depth: 4"));
    assert!(yaml.contains("  # max_cyclomatic_complexity: 15"));
    assert!(yaml.contains("  # package_dependency_direction:"));
    assert!(yaml.contains("  #   layers: []"));
    assert!(!yaml.contains("\n  no_nested_types:"));
    assert!(!yaml.contains("\noverrides:"));
    assert!(exclude.contains("legacy"));

    let loaded = load_config(dir.path(), None).expect("generated config loads");
    assert_eq!(loaded.raw.severity, Some(archmonitor_core::Severity::Warn));
    assert!(loaded.raw.rules.contains_key("max_package_width"));
    assert!(loaded.raw.rules.contains_key("no_package_cycles"));
    assert!(!loaded.raw.rules.contains_key("no_nested_types"));
    assert!(!loaded
        .raw
        .rules
        .contains_key("package_dependency_direction"));
}

#[test]
fn init_polyglot_adds_commented_override_examples() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("pom.xml"), "<project/>");
    write(&dir.path().join("src/App.java"), "class App {}");
    write(&dir.path().join("package.json"), "{}");
    write(&dir.path().join("src/app.ts"), "export const n = 1;");

    let result = init_in(&dir);
    assert!(result.detected_languages.len() > 1);

    let yaml = fs::read_to_string(dir.path().join("archmonitor.yaml")).unwrap();
    assert!(yaml.contains("# Detected languages:"));
    assert!(yaml.contains("java"));
    assert!(yaml.contains("typescript"));
    assert!(yaml.contains("# overrides:"));
    assert!(yaml.contains("#   - languages: [java]"));
    assert!(yaml.contains("#   - languages: [typescript]"));
    assert!(yaml.contains("severity: warn"));
}

/// Uncomment every rule and override that `init` offers, and load the result.
fn fully_enabled_config(format: ConfigFormat) -> RawConfig {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("src/App.java"), "class App {}");
    write(&dir.path().join("src/app.py"), "x = 1");
    init_project(&InitOptions {
        project_root: dir.path().to_path_buf(),
        add_hooks: false,
        format,
    })
    .unwrap();
    let path = dir.path().join(format.file_name());
    let text = fs::read_to_string(&path).unwrap();
    let (header, settings) = text.split_once("version").unwrap();
    assert!(header.contains(SCHEMA_URL), "{header}");
    let enabled: Vec<String> = settings
        .lines()
        .filter(|line| !(line.contains("# ") && line.ends_with('.')))
        .map(|line| line.replacen("# ", "", 1))
        .collect();
    write(&path, &format!("version{}", enabled.join("\n")));
    load_config(dir.path(), None).unwrap().raw
}

#[test]
fn init_offers_the_same_settings_in_every_format() {
    let expected = fully_enabled_config(ConfigFormat::Yaml);
    assert_eq!(expected.rules.len(), BUILTIN_RULE_IDS.len());
    assert_eq!(expected.overrides.len(), 2);
    for (_, format) in CONFIG_FILES {
        assert_eq!(fully_enabled_config(*format), expected, "{format:?}");
    }
}

#[test]
fn init_refuses_to_overwrite_existing_config() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("archmonitor.yaml"), "version: 1\n");
    let err = init_project(&InitOptions {
        project_root: dir.path().to_path_buf(),
        add_hooks: false,
        format: ConfigFormat::Yaml,
    })
    .unwrap_err();
    assert!(matches!(err, InitError::AlreadyInitialized(_)));
}

#[test]
fn init_writes_cargo_gradle_and_cmake_hooks() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("Cargo.toml"), "[package]\nname='demo'\n");
    write(&dir.path().join("src/lib.rs"), "pub fn n() {}");
    write(&dir.path().join("build.gradle"), "plugins { id 'java' }\n");
    write(&dir.path().join("src/main/java/App.java"), "class App {}");
    write(&dir.path().join("CMakeLists.txt"), "project(demo)\n");
    write(&dir.path().join("native/lib.cpp"), "int n = 1;");

    let result = init_project(&InitOptions {
        project_root: dir.path().to_path_buf(),
        add_hooks: true,
        format: ConfigFormat::Yaml,
    })
    .expect("init");

    assert!(!dir.path().join(".cargo/config.toml").exists());
    assert!(dir.path().join("archmonitor.gradle").exists());
    let gradle = fs::read_to_string(dir.path().join("build.gradle")).unwrap();
    assert!(gradle.contains("apply from: \"archmonitor.gradle\""));
    assert!(dir.path().join("cmake/ArchMonitor.cmake").exists());
    assert!(dir.path().join("cmake/archmonitor_run.cmake").exists());
    let cmake = fs::read_to_string(dir.path().join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("archmonitor_check()"));
    assert!(result
        .written
        .iter()
        .any(|path| path.ends_with("archmonitor.gradle")));
}

#[test]
fn init_skips_hooks_when_disabled() {
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("build.gradle"), "plugins { id 'java' }\n");
    write(&dir.path().join("src/main/java/App.java"), "class App {}");

    init_in(&dir);
    assert!(!dir.path().join("archmonitor.gradle").exists());
}

#[test]
fn init_skips_gradle_hook_when_plugin_already_applied() {
    let dir = TempDir::new().unwrap();
    write(
        &dir.path().join("build.gradle"),
        "plugins { id 'dev.archmonitor' }\n",
    );
    write(&dir.path().join("src/main/java/App.java"), "class App {}");

    init_project(&InitOptions {
        project_root: dir.path().to_path_buf(),
        add_hooks: true,
        format: ConfigFormat::Yaml,
    })
    .expect("init");

    assert!(!dir.path().join("archmonitor.gradle").exists());
    let gradle = fs::read_to_string(dir.path().join("build.gradle")).unwrap();
    assert!(!gradle.contains("apply from: \"archmonitor.gradle\""));
}

#[test]
fn detect_languages_skips_dependency_trees() {
    let dir = TempDir::new().unwrap();
    write(
        &dir.path().join("node_modules/pkg/index.js"),
        "module.exports = 1;",
    );
    write(&dir.path().join("target/debug/build.rs"), "fn main() {}");
    write(&dir.path().join("src/lib.rs"), "pub fn n() {}");
    write(
        &dir.path().join("obj/Debug/Generated.cs"),
        "namespace Generated; class G {}",
    );
    assert_eq!(detect_languages(dir.path()), vec!["rust".to_string()]);
}

#[test]
fn detect_languages_reads_a_bin_directory() {
    // Node keeps its commands in `bin`, and a check reads them.
    let dir = TempDir::new().unwrap();
    write(&dir.path().join("package.json"), "{}");
    write(&dir.path().join("bin/cli.ts"), "export {};");
    assert_eq!(detect_languages(dir.path()), vec!["typescript".to_string()]);

    let dir = TempDir::new().unwrap();
    write(&dir.path().join("bin/tool.py"), "x = 1");
    assert_eq!(detect_languages(dir.path()), vec!["python".to_string()]);
}

/// The published crate cannot reach files outside its directory, so the CMake
/// adapter is kept twice.
#[test]
fn cmake_templates_match_the_published_adapter() {
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| fs::read_to_string(core.join(path)).expect(path);
    for file in ["ArchMonitor.cmake", "archmonitor_run.cmake"] {
        assert_eq!(
            read(&format!("templates/{file}")),
            read(&format!("../../integrations/cmake/{file}")),
            "{file} differs"
        );
    }
}
