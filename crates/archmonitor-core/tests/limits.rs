use archmonitor_core::{
    builtin_rules, ArchGraph, ConfigFormat, GraphFile, GraphFunction, GraphPackage, GraphType,
    LoadedConfig, PolicyIndex, RawConfig, RuleEngine, RuleTable, RuleValue, Severity,
};
use archmonitor_plugin_api::{LanguageId, PackageId, TypeId, TypeKind};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn evaluate(graph: &ArchGraph, rules: &[(&str, RuleValue)]) -> Vec<archmonitor_core::Finding> {
    let mut map = BTreeMap::new();
    for (id, value) in rules {
        map.insert((*id).to_string(), value.clone());
    }
    let raw = RawConfig {
        severity: Some(Severity::Error),
        rules: map,
        ..RawConfig::default()
    };
    let policies = PolicyIndex::new(LoadedConfig {
        path: PathBuf::from("archmonitor.yaml"),
        format: ConfigFormat::Yaml,
        ignored_toml: None,
        raw,
        exclude_patterns: Vec::new(),
        nested: Vec::new(),
    });
    RuleEngine::new(builtin_rules()).evaluate(graph, &policies)
}

fn rust_file(path: &str, lines: u32) -> GraphFile {
    rust_file_counts(path, lines, lines)
}

fn rust_file_counts(path: &str, lines: u32, code_lines: u32) -> GraphFile {
    GraphFile {
        path: PathBuf::from(path),
        language: LanguageId::rust(),
        line_count: lines,
        code_line_count: code_lines,
    }
}

fn rust_function(name: &str, file: &str, lines: u32, nest: u32, cyclo: u32) -> GraphFunction {
    GraphFunction {
        name: name.into(),
        scope: None,
        language: LanguageId::rust(),
        file: PathBuf::from(file),
        line: 1,
        line_count: lines,
        nesting_depth: nest,
        declaration: None,
        cyclomatic_complexity: cyclo,
    }
}

fn rust_type(file: &str, name: &str, nested: bool) -> GraphType {
    GraphType {
        id: TypeId::new(&LanguageId::rust(), file, name, 1),
        name: name.into(),
        qualified_name: name.into(),
        package_id: PackageId::new(&LanguageId::rust(), "app"),
        language: LanguageId::rust(),
        file: PathBuf::from(file),
        line: 1,
        kind: TypeKind::Struct,
        parent_type: None,
        is_contract: false,
        is_concrete: true,
        is_nested: nested,
        nested_in_function: false,
        is_static_nested: false,
    }
}

#[test]
fn max_types_per_file_counts_only_top_level_types() {
    let mut graph = ArchGraph::default();
    graph.files.push(rust_file("src/wide.rs", 20));
    for name in ["A", "B", "C"] {
        graph.types.insert(
            rust_type("src/wide.rs", name, false).id.clone(),
            rust_type("src/wide.rs", name, false),
        );
    }
    graph.types.insert(
        rust_type("src/wide.rs", "Nested", true).id.clone(),
        rust_type("src/wide.rs", "Nested", true),
    );
    let findings = evaluate(&graph, &[("max_types_per_file", RuleValue::Number(2))]);
    assert_eq!(findings.len(), 1);
    assert!(findings[0].message.contains("3 top-level type"));
}

#[test]
fn max_lines_per_file_flags_long_files() {
    let mut graph = ArchGraph::default();
    graph.files.push(rust_file("src/long.rs", 12));
    let findings = evaluate(&graph, &[("max_lines_per_file", RuleValue::Number(10))]);
    assert_eq!(findings.len(), 1);
}

#[test]
fn max_lines_per_file_skips_comment_lines_by_default() {
    let mut graph = ArchGraph::default();
    graph
        .files
        .push(rust_file_counts("src/commented.rs", 12, 4));
    let findings = evaluate(&graph, &[("max_lines_per_file", RuleValue::Number(10))]);
    assert!(findings.is_empty());
}

#[test]
fn max_lines_per_file_can_count_comment_lines() {
    let mut graph = ArchGraph::default();
    graph
        .files
        .push(rust_file_counts("src/commented.rs", 12, 4));
    let findings = evaluate(
        &graph,
        &[(
            "max_lines_per_file",
            RuleValue::Table(Box::new(RuleTable {
                max: Some(10),
                skip_comments: Some(false),
                ..RuleTable::default()
            })),
        )],
    );
    assert_eq!(findings.len(), 1);
    assert!(findings[0].message.contains("12 line"));
}

#[test]
fn function_limit_rules_flag_size_nesting_and_complexity() {
    let mut graph = ArchGraph::default();
    graph
        .functions
        .push(rust_function("work", "src/lib.rs", 90, 5, 16));
    let findings = evaluate(
        &graph,
        &[
            ("max_function_lines", RuleValue::Number(80)),
            ("max_nesting_depth", RuleValue::Number(4)),
            ("max_cyclomatic_complexity", RuleValue::Number(15)),
        ],
    );
    let ids: Vec<_> = findings
        .iter()
        .map(|finding| finding.rule_id.as_str())
        .collect();
    assert!(ids.contains(&"max_function_lines"));
    assert!(ids.contains(&"max_nesting_depth"));
    assert!(ids.contains(&"max_cyclomatic_complexity"));
}

#[test]
fn stub_skips_function_limit_rules() {
    let mut graph = ArchGraph::default();
    graph.functions.push(GraphFunction {
        name: "work".into(),
        scope: None,
        language: LanguageId::stub(),
        file: PathBuf::from("src/app.stub"),
        line: 1,
        line_count: 90,
        nesting_depth: 5,
        declaration: None,
        cyclomatic_complexity: 16,
    });
    let findings = evaluate(
        &graph,
        &[
            ("max_function_lines", RuleValue::Number(80)),
            ("max_nesting_depth", RuleValue::Number(4)),
            ("max_cyclomatic_complexity", RuleValue::Number(15)),
        ],
    );
    assert!(findings.is_empty());
}

#[test]
fn file_rules_use_package_language_from_discovered_files() {
    let mut graph = ArchGraph::default();
    graph.packages.insert(
        PackageId::new(&LanguageId::rust(), "app"),
        GraphPackage {
            id: PackageId::new(&LanguageId::rust(), "app"),
            name: "app".into(),
            language: LanguageId::rust(),
            path: PathBuf::from("src"),
            parent: None,
            children: Vec::new(),
            files: vec![PathBuf::from("src/lib.rs")],
        },
    );
    graph.files.push(rust_file("src/lib.rs", 8));
    let findings = evaluate(&graph, &[("max_lines_per_file", RuleValue::Number(400))]);
    assert!(findings.is_empty());
}
