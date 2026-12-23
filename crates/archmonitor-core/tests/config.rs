use archmonitor_core::{load_config, ConfigFormat};
use std::fs;
use tempfile::TempDir;

fn write(dir: &TempDir, name: &str, contents: &str) {
    fs::write(dir.path().join(name), contents).unwrap();
}

#[test]
fn yaml_is_primary_and_yml_is_accepted() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        "version: 1\nroots: [src]\nrules:\n  max_package_width: 8\n",
    );
    let loaded = load_config(dir.path(), None).unwrap();
    assert_eq!(loaded.format, ConfigFormat::Yaml);
    assert!(loaded.path.ends_with("archmonitor.yaml"));
    assert_eq!(loaded.raw.roots, vec!["src".to_string()]);
    assert!(loaded.ignored_toml.is_none());
}

#[test]
fn yml_is_used_when_yaml_is_absent() {
    let dir = TempDir::new().unwrap();
    write(&dir, "archmonitor.yml", "version: 1\nseverity: warn\n");
    let loaded = load_config(dir.path(), None).unwrap();
    assert_eq!(loaded.format, ConfigFormat::Yaml);
    assert!(loaded.path.ends_with("archmonitor.yml"));
}

#[test]
fn toml_is_accepted_when_yaml_is_absent() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.toml",
        "version = 1\nroots = [\"src\"]\nseverity = \"warn\"\n\n[rules]\nmax_package_width = 12\nno_package_cycles = true\n",
    );
    let loaded = load_config(dir.path(), None).unwrap();
    assert_eq!(loaded.format, ConfigFormat::Toml);
    assert!(loaded.path.ends_with("archmonitor.toml"));
    assert_eq!(loaded.raw.roots, vec!["src".to_string()]);
    assert!(loaded.ignored_toml.is_none());
}

#[test]
fn yaml_wins_when_toml_also_exists() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        "version: 1\nrules:\n  max_package_width: 8\n",
    );
    write(
        &dir,
        "archmonitor.toml",
        "version = 1\n[rules]\nmax_package_width = 99\n",
    );
    let loaded = load_config(dir.path(), None).unwrap();
    assert_eq!(loaded.format, ConfigFormat::Yaml);
    assert!(loaded.path.ends_with("archmonitor.yaml"));
    let ignored = loaded.ignored_toml.expect("ignored toml path");
    assert!(ignored.ends_with("archmonitor.toml"));
    match loaded.raw.rules.get("max_package_width") {
        Some(archmonitor_core::RuleValue::Number(8)) => {}
        other => panic!("expected yaml width 8, got {other:?}"),
    }
}

#[test]
fn omitted_roots_and_exclude_still_load() {
    let dir = TempDir::new().unwrap();
    write(&dir, "archmonitor.yaml", "version: 1\n");
    let loaded = load_config(dir.path(), None).unwrap();
    assert!(loaded.raw.roots.is_empty());
    assert!(loaded
        .exclude_patterns
        .iter()
        .any(|pattern| pattern.contains("node_modules")));
    assert!(loaded
        .exclude_patterns
        .iter()
        .any(|pattern| pattern.contains("target")));
}

#[test]
fn an_empty_exclude_list_turns_the_defaults_off() {
    for (file, config) in [
        ("archmonitor.yaml", "exclude: []\n"),
        ("archmonitor.toml", "exclude = []\n"),
    ] {
        let dir = TempDir::new().unwrap();
        write(&dir, file, config);
        let loaded = load_config(dir.path(), None).unwrap();
        assert_eq!(loaded.exclude_patterns, [""; 0], "{file}");
    }
    // The file adds to an empty list, as it does to any other.
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        "exclude: []\nexclude_from: archmonitor.exclude\n",
    );
    write(&dir, "archmonitor.exclude", "gen\n");
    let loaded = load_config(dir.path(), None).unwrap();
    assert_eq!(loaded.exclude_patterns, ["gen"]);
}

#[test]
fn exclude_from_ignores_blank_lines_and_comments() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        "version: 1\nexclude: [\"**/legacy/**\"]\nexclude_from: archmonitor.exclude\n",
    );
    write(
        &dir,
        "archmonitor.exclude",
        "\n# generated\nlegacy/Old.java\n\n  \nsrc/skip_me.ts\n# trailing comment\n",
    );
    let loaded = load_config(dir.path(), None).unwrap();
    assert!(loaded.exclude_patterns.iter().any(|p| p == "**/legacy/**"));
    assert!(loaded
        .exclude_patterns
        .iter()
        .any(|p| p == "legacy/Old.java"));
    assert!(loaded
        .exclude_patterns
        .iter()
        .any(|p| p == "src/skip_me.ts"));
    assert!(!loaded.exclude_patterns.iter().any(|p| p.starts_with('#')));
}

#[test]
fn long_exclude_from_file_is_loaded() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        "version: 1\nexclude_from: archmonitor.exclude\n",
    );
    let mut body = String::from("# legacy paths\n");
    for i in 0..750 {
        body.push_str(&format!("legacy/File{i}.java\n"));
    }
    write(&dir, "archmonitor.exclude", &body);
    let loaded = load_config(dir.path(), None).unwrap();
    assert!(loaded.exclude_patterns.len() >= 750);
    assert!(loaded
        .exclude_patterns
        .iter()
        .any(|p| p == "legacy/File749.java"));
}

#[test]
fn explicit_config_path_is_honored() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "custom.toml",
        "version = 1\n[rules]\nmax_package_depth = 3\n",
    );
    let loaded = load_config(dir.path(), Some(std::path::Path::new("custom.toml"))).unwrap();
    assert_eq!(loaded.format, ConfigFormat::Toml);
    match loaded.raw.rules.get("max_package_depth") {
        Some(archmonitor_core::RuleValue::Number(3)) => {}
        other => panic!("expected depth 3, got {other:?}"),
    }
}
