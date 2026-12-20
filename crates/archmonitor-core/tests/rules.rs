use archmonitor_core::{
    builtin_rules, load_config, ArchGraph, ConfigFormat, GraphPackage, GraphType, LoadedConfig,
    PolicyIndex, RawConfig, ResolvedEdge, RuleEngine, RuleValue, Severity,
};
use archmonitor_plugin_api::{
    ImplementationFact, InjectionFact, InjectionSite, LanguageId, PackageId, TypeId, TypeKind,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn engine() -> RuleEngine {
    RuleEngine::new(builtin_rules())
}

fn evaluate(graph: &ArchGraph, policies: &PolicyIndex) -> Vec<archmonitor_core::Finding> {
    engine().evaluate(graph, policies)
}

fn findings_for(
    findings: Vec<archmonitor_core::Finding>,
    rule_id: &str,
) -> Vec<archmonitor_core::Finding> {
    findings
        .into_iter()
        .filter(|finding| finding.rule_id == rule_id)
        .collect()
}

fn loaded_config(rules: BTreeMap<String, RuleValue>) -> LoadedConfig {
    let raw = RawConfig {
        severity: Some(Severity::Warn),
        rules,
        ..RawConfig::default()
    };
    LoadedConfig {
        path: PathBuf::from("archmonitor.yaml"),
        format: ConfigFormat::Yaml,
        ignored_toml: None,
        raw,
        exclude_patterns: Vec::new(),
    }
}

fn policies_from_values(pairs: &[(&str, RuleValue)]) -> PolicyIndex {
    let mut rules = BTreeMap::new();
    for (id, value) in pairs {
        rules.insert((*id).to_string(), value.clone());
    }
    PolicyIndex::new(loaded_config(rules))
}

fn load_yaml(yaml: &str) -> (TempDir, PolicyIndex) {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), yaml).unwrap();
    let loaded = load_config(dir.path(), None).unwrap();
    (dir, PolicyIndex::new(loaded))
}

fn pkg_id(language: &LanguageId, name: &str) -> PackageId {
    PackageId::new(language, name)
}

fn type_id(language: &LanguageId, file: &str, name: &str, line: u32) -> TypeId {
    TypeId::new(language, file, name, line)
}

fn package(
    language: &LanguageId,
    name: &str,
    path: &str,
    parent: Option<PackageId>,
    files: &[&str],
) -> GraphPackage {
    GraphPackage {
        id: pkg_id(language, name),
        name: name.into(),
        language: language.clone(),
        path: PathBuf::from(path),
        parent,
        children: Vec::new(),
        files: files.iter().map(PathBuf::from).collect(),
    }
}

fn attach_children(graph: &mut ArchGraph) {
    let parents: Vec<(PackageId, PackageId)> = graph
        .packages
        .values()
        .filter_map(|pkg| pkg.parent.clone().map(|parent| (parent, pkg.id.clone())))
        .collect();
    for (parent, child) in parents {
        if let Some(pkg) = graph.packages.get_mut(&parent) {
            if !pkg.children.contains(&child) {
                pkg.children.push(child);
            }
        }
    }
}

fn insert_package(graph: &mut ArchGraph, package: GraphPackage) {
    graph.packages.insert(package.id.clone(), package);
}

#[derive(Clone, Copy)]
enum TypeRole {
    Contract,
    Concrete,
    Neither,
}

fn graph_type(
    language: &LanguageId,
    package: &str,
    file: &str,
    name: &str,
    line: u32,
    kind: TypeKind,
    role: TypeRole,
) -> GraphType {
    let (is_contract, is_concrete) = match role {
        TypeRole::Contract => (true, false),
        TypeRole::Concrete => (false, true),
        TypeRole::Neither => (false, false),
    };
    GraphType {
        id: type_id(language, file, name, line),
        name: name.into(),
        qualified_name: name.into(),
        package_id: pkg_id(language, package),
        language: language.clone(),
        file: PathBuf::from(file),
        line,
        kind,
        parent_type: None,
        is_contract,
        is_concrete,
        is_nested: false,
        nested_in_function: false,
        is_static_nested: false,
    }
}

fn insert_type(graph: &mut ArchGraph, ty: GraphType) {
    graph.types.insert(ty.id.clone(), ty);
}

fn edge(
    language: &LanguageId,
    from: &str,
    from_file: &str,
    to: &str,
    to_file: Option<&str>,
    line: u32,
) -> ResolvedEdge {
    ResolvedEdge {
        from_package: pkg_id(language, from),
        from_file: PathBuf::from(from_file),
        to_package: pkg_id(language, to),
        to_file: to_file.map(PathBuf::from),
        line,
        raw_target: to.into(),
    }
}

fn implementation(
    language: &LanguageId,
    implementor_file: &str,
    implementor: &str,
    implementor_line: u32,
    contract_file: &str,
    contract: &str,
    contract_line: u32,
) -> ImplementationFact {
    ImplementationFact {
        implementor: type_id(language, implementor_file, implementor, implementor_line),
        contract: type_id(language, contract_file, contract, contract_line),
        file: PathBuf::from(implementor_file),
        line: implementor_line,
    }
}

#[test]
fn builtin_rules_registers_every_plan_rule() {
    let ids: Vec<_> = builtin_rules().iter().map(|rule| rule.id()).collect();
    assert_eq!(
        ids,
        vec![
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
            "forbidden_dependencies",
            "max_types_per_package",
            "max_types_per_file",
            "max_lines_per_file",
            "max_function_lines",
            "max_nesting_depth",
            "max_cyclomatic_complexity",
        ]
    );
}

#[test]
fn disabled_or_absent_rules_emit_nothing() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["A.java", "B.java", "C.java"]),
    );
    let policies = policies_from_values(&[]);
    assert!(evaluate(&graph, &policies).is_empty());
}

#[test]
fn severity_off_emits_nothing() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["A.java", "B.java", "C.java"]),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width:
    max: 1
    severity: off
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "max_package_width").is_empty());
}

#[test]
fn min_interface_implementations_counts_only_concrete_and_transitive() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "api", "api", None, &["Port.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "Port.java",
            "Port",
            1,
            TypeKind::Interface,
            TypeRole::Contract,
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "ApiRequester.java",
            "ApiRequester",
            1,
            TypeKind::AbstractClass,
            TypeRole::Contract,
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "TvDbRequester.java",
            "TvDbRequester",
            1,
            TypeKind::Class,
            TypeRole::Concrete,
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "TheMovieDbRequester.java",
            "TheMovieDbRequester",
            1,
            TypeKind::Class,
            TypeRole::Concrete,
        ),
    );
    graph.implementations = vec![
        implementation(
            &java,
            "ApiRequester.java",
            "ApiRequester",
            1,
            "Port.java",
            "Port",
            1,
        ),
        implementation(
            &java,
            "TvDbRequester.java",
            "TvDbRequester",
            1,
            "ApiRequester.java",
            "ApiRequester",
            1,
        ),
        implementation(
            &java,
            "TheMovieDbRequester.java",
            "TheMovieDbRequester",
            1,
            "ApiRequester.java",
            "ApiRequester",
            1,
        ),
    ];

    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(2))]);
    let findings = evaluate(&graph, &policies);
    assert!(
        findings_for(findings.clone(), "min_interface_implementations")
            .iter()
            .all(|finding| finding.type_name.as_deref() != Some("Port")),
        "Port should see two concrete descendants through abstract ApiRequester: {findings:?}"
    );
    let abstract_findings: Vec<_> = findings_for(findings.clone(), "min_interface_implementations")
        .into_iter()
        .filter(|finding| finding.type_name.as_deref() == Some("ApiRequester"))
        .collect();
    assert!(
        abstract_findings.is_empty(),
        "ApiRequester has two concrete implementors"
    );
}

#[test]
fn min_interface_implementations_flags_too_few_concrete_types() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "api", "api", None, &["Port.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "Port.java",
            "Port",
            4,
            TypeKind::Interface,
            TypeRole::Contract,
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "AbstractPort.java",
            "AbstractPort",
            2,
            TypeKind::AbstractClass,
            TypeRole::Neither,
        ),
    );
    graph.implementations = vec![implementation(
        &java,
        "AbstractPort.java",
        "AbstractPort",
        2,
        "Port.java",
        "Port",
        4,
    )];

    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
    let findings = findings_for(evaluate(&graph, &policies), "min_interface_implementations");
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding.severity, Severity::Warn);
    assert_eq!(finding.file.as_deref(), Some(Path::new("Port.java")));
    assert_eq!(finding.line, Some(4));
    assert_eq!(finding.type_name.as_deref(), Some("Port"));
    assert_eq!(finding.package.as_deref(), Some("api"));
}

#[test]
fn javascript_and_c_graphs_without_contracts_emit_no_interface_findings() {
    for language in [LanguageId::javascript(), LanguageId::c()] {
        let mut graph = ArchGraph::default();
        insert_package(
            &mut graph,
            package(&language, "src", "src", None, &["index.js"]),
        );
        insert_type(
            &mut graph,
            graph_type(
                &language,
                "src",
                "index.js",
                "Widget",
                1,
                TypeKind::Class,
                TypeRole::Concrete,
            ),
        );
        let policies =
            policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
        assert!(
            findings_for(evaluate(&graph, &policies), "min_interface_implementations").is_empty()
        );
    }
}

#[test]
fn max_package_width_counts_subpackages_and_direct_source_modules() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &ts,
            "src",
            "src",
            None,
            &["src/a.ts", "src/b.ts", "src/c.ts"],
        ),
    );
    insert_package(
        &mut graph,
        package(
            &ts,
            "src/lib",
            "src/lib",
            Some(pkg_id(&ts, "src")),
            &["src/lib/index.ts"],
        ),
    );
    attach_children(&mut graph);

    let pass = policies_from_values(&[("max_package_width", RuleValue::Number(4))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_width").is_empty());

    let fail = policies_from_values(&[("max_package_width", RuleValue::Number(3))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_width");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("src"));
    assert!(findings[0].message.contains("width 4"));
}

#[test]
fn max_package_width_honors_language_override() {
    let java = LanguageId::java();
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "backend",
            "backend",
            None,
            &["A.java", "B.java", "C.java"],
        ),
    );
    insert_package(
        &mut graph,
        package(&ts, "frontend", "frontend", None, &["a.ts", "b.ts", "c.ts"]),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: 2
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "max_package_width");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("backend"));
}

#[test]
fn max_package_depth_counts_nesting_from_source_root() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    let names = ["crate", "crate::a", "crate::a::b", "crate::a::b::c"];
    for (index, name) in names.iter().enumerate() {
        let parent = if index == 0 {
            None
        } else {
            Some(pkg_id(&rust, names[index - 1]))
        };
        insert_package(
            &mut graph,
            package(&rust, name, name, parent, &[&format!("{name}.rs")]),
        );
    }
    attach_children(&mut graph);

    let pass = policies_from_values(&[("max_package_depth", RuleValue::Number(3))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_depth").is_empty());

    let fail = policies_from_values(&[("max_package_depth", RuleValue::Number(2))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_depth");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("crate::a::b::c"));
}

#[test]
fn max_injected_dependencies_adds_field_injection_to_constructor_budget() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "svc", "svc", None, &["WatchTogetherService.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "svc",
            "WatchTogetherService.java",
            "WatchTogetherService",
            10,
            TypeKind::Class,
            TypeRole::Concrete,
        ),
    );
    let ty = type_id(
        &java,
        "WatchTogetherService.java",
        "WatchTogetherService",
        10,
    );
    graph.injections = vec![
        InjectionFact {
            type_id: ty.clone(),
            site: InjectionSite::Constructor,
            collaborator_count: 7,
            collaborators: vec!["a".into(); 7],
            file: PathBuf::from("WatchTogetherService.java"),
            line: 12,
        },
        InjectionFact {
            type_id: ty,
            site: InjectionSite::Field,
            collaborator_count: 2,
            collaborators: vec!["b".into(), "c".into()],
            file: PathBuf::from("WatchTogetherService.java"),
            line: 8,
        },
    ];

    let pass = policies_from_values(&[("max_injected_dependencies", RuleValue::Number(9))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_injected_dependencies").is_empty());

    let fail = policies_from_values(&[("max_injected_dependencies", RuleValue::Number(8))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_injected_dependencies");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].type_name.as_deref(),
        Some("WatchTogetherService")
    );
    assert_eq!(findings[0].line, Some(12));
    assert!(findings[0].message.contains("injects 9"));
}

#[test]
fn package_dependency_direction_enforces_ordered_layers_and_may_depend_on() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for name in ["web", "domain", "persistence"] {
        insert_package(
            &mut graph,
            package(&java, name, name, None, &[&format!("{name}.java")]),
        );
    }
    graph.edges = vec![
        edge(&java, "web", "web.java", "domain", Some("domain.java"), 3),
        edge(
            &java,
            "persistence",
            "persistence.java",
            "web",
            Some("web.java"),
            4,
        ),
    ];

    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    layers: [web, domain, persistence]
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "package_dependency_direction");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("persistence"));
    assert_eq!(findings[0].line, Some(4));

    let (_dir, explicit) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    may_depend_on:
      web: [domain]
      domain: [persistence]
      persistence: []
"#,
    );
    let findings = findings_for(evaluate(&graph, &explicit), "package_dependency_direction");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("persistence"));
}

#[test]
fn direction_and_cycle_rules_skip_unresolved_targets() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "web", "web", None, &["web.java"]),
    );
    graph.edges = vec![ResolvedEdge {
        from_package: pkg_id(&java, "web"),
        from_file: PathBuf::from("web.java"),
        to_package: pkg_id(&java, "missing"),
        to_file: None,
        line: 2,
        raw_target: "missing".into(),
    }];
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    layers: [web, domain]
  no_package_cycles: true
  no_internal_imports: true
  forbidden_dependencies:
    forbidden:
      - from: web
        to: missing
"#,
    );
    let findings = evaluate(&graph, &policies);
    assert!(findings_for(findings.clone(), "package_dependency_direction").is_empty());
    assert!(findings_for(findings.clone(), "no_package_cycles").is_empty());
    assert!(findings_for(findings.clone(), "no_internal_imports").is_empty());
    assert!(findings_for(findings.clone(), "forbidden_dependencies").is_empty());
}

#[test]
fn no_package_cycles_reports_multi_package_cycles_and_ignores_self_edges() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(&mut graph, package(&java, "a", "a", None, &["A.java"]));
    insert_package(&mut graph, package(&java, "b", "b", None, &["B.java"]));
    graph.edges = vec![
        edge(&java, "a", "A.java", "b", Some("B.java"), 1),
        edge(&java, "b", "B.java", "a", Some("A.java"), 2),
        edge(&java, "a", "A.java", "a", Some("A.java"), 3),
    ];
    let policies = policies_from_values(&[("no_package_cycles", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_package_cycles");
    assert_eq!(findings.len(), 1);
    assert!(findings[0].message.contains("a"));
    assert!(findings[0].message.contains("b"));
}

#[test]
fn max_package_fan_out_counts_distinct_foreign_packages() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for name in ["app", "a", "b", "c"] {
        insert_package(
            &mut graph,
            package(&java, name, name, None, &[&format!("{name}.java")]),
        );
    }
    graph.edges = vec![
        edge(&java, "app", "app.java", "a", Some("a.java"), 1),
        edge(&java, "app", "app.java", "a", Some("a.java"), 2),
        edge(&java, "app", "app.java", "b", Some("b.java"), 3),
        edge(&java, "app", "app.java", "c", Some("c.java"), 4),
        edge(&java, "app", "app.java", "app", Some("app.java"), 5),
    ];
    let pass = policies_from_values(&[("max_package_fan_out", RuleValue::Number(3))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_fan_out").is_empty());
    let fail = policies_from_values(&[("max_package_fan_out", RuleValue::Number(2))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_fan_out");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("app"));
}

#[test]
fn no_internal_imports_allows_public_entries_and_fully_public_packages() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&ts, "app", "src/app", None, &["src/app/main.ts"]),
    );
    insert_package(
        &mut graph,
        package(
            &ts,
            "api",
            "src/api",
            None,
            &["src/api/index.ts", "src/api/http.ts"],
        ),
    );
    insert_package(
        &mut graph,
        package(&ts, "legacy", "src/legacy", None, &["src/legacy/old.ts"]),
    );

    graph.edges = vec![
        edge(
            &ts,
            "app",
            "src/app/main.ts",
            "api",
            Some("src/api/index.ts"),
            1,
        ),
        edge(
            &ts,
            "app",
            "src/app/main.ts",
            "legacy",
            Some("src/legacy/old.ts"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    assert!(findings_for(evaluate(&graph, &policies), "no_internal_imports").is_empty());

    graph.edges.push(edge(
        &ts,
        "app",
        "src/app/main.ts",
        "api",
        Some("src/api/http.ts"),
        3,
    ));
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].file.as_deref(),
        Some(Path::new("src/app/main.ts"))
    );
    assert_eq!(findings[0].line, Some(3));
}

#[test]
fn no_internal_imports_flags_internal_and_impl_path_segments() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "com.example", "com/example", None, &["A.java"]),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "com.example.internal",
            "com/example/internal",
            Some(pkg_id(&java, "com.example")),
            &["Secret.java"],
        ),
    );
    attach_children(&mut graph);
    graph.edges = vec![edge(
        &java,
        "com.example",
        "A.java",
        "com.example.internal",
        Some("Secret.java"),
        7,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("com.example"));
}

#[test]
fn no_internal_imports_allows_same_package_and_skips_unresolved() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &ts,
            "api",
            "src/api",
            None,
            &["src/api/index.ts", "src/api/http.ts"],
        ),
    );
    graph.edges = vec![edge(
        &ts,
        "api",
        "src/api/index.ts",
        "api",
        Some("src/api/http.ts"),
        1,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    assert!(findings_for(evaluate(&graph, &policies), "no_internal_imports").is_empty());
}

#[test]
fn no_nested_types_honors_allow_static_nested_and_excludes() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "export", "export", None, &["CsvReader.java"]),
    );
    let mut nested = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "CsvReader.ParseState",
        20,
        TypeKind::Class,
        TypeRole::Concrete,
    );
    nested.is_nested = true;
    nested.is_static_nested = true;
    nested.parent_type = Some(type_id(&java, "CsvReader.java", "CsvReader", 1));
    insert_type(&mut graph, nested);

    let mut local = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "LocalHelper",
        40,
        TypeKind::Class,
        TypeRole::Concrete,
    );
    local.is_nested = true;
    local.nested_in_function = true;
    insert_type(&mut graph, local);

    let (_dir, deny) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    allow_static_nested: false
"#,
    );
    let findings = findings_for(evaluate(&graph, &deny), "no_nested_types");
    assert_eq!(findings.len(), 2);

    let (_dir, allow) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    allow_static_nested: true
"#,
    );
    let findings = findings_for(evaluate(&graph, &allow), "no_nested_types");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].type_name.as_deref(), Some("LocalHelper"));

    let (_dir, excluded) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    exclude: ["**/*CsvReader.java"]
"#,
    );
    assert!(findings_for(evaluate(&graph, &excluded), "no_nested_types").is_empty());
}

#[test]
fn rust_nested_modules_are_packages_not_nested_types() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&rust, "crate", "src", None, &["src/lib.rs"]),
    );
    insert_package(
        &mut graph,
        package(
            &rust,
            "crate::api",
            "src/api",
            Some(pkg_id(&rust, "crate")),
            &["src/api/mod.rs"],
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &rust,
            "crate::api",
            "src/api/mod.rs",
            "Client",
            1,
            TypeKind::Struct,
            TypeRole::Concrete,
        ),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types: true
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "no_nested_types").is_empty());
}

#[test]
fn no_production_depends_on_test_flags_production_edges_into_test_paths() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "main",
            "src/main/java",
            None,
            &["src/main/java/App.java"],
        ),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "test",
            "src/test/java",
            None,
            &["src/test/java/AppTest.java"],
        ),
    );
    graph.edges = vec![
        edge(
            &java,
            "main",
            "src/main/java/App.java",
            "test",
            Some("src/test/java/AppTest.java"),
            5,
        ),
        edge(
            &java,
            "test",
            "src/test/java/AppTest.java",
            "main",
            Some("src/main/java/App.java"),
            6,
        ),
    ];
    let policies =
        policies_from_values(&[("no_production_depends_on_test", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_production_depends_on_test");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].file.as_deref(),
        Some(Path::new("src/main/java/App.java"))
    );
    assert_eq!(findings[0].line, Some(5));
}

#[test]
fn forbidden_dependencies_match_package_name_or_path_globs() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "ui", "src/ui", None, &["src/ui/App.java"]),
    );
    insert_package(
        &mut graph,
        package(&java, "db", "src/db", None, &["src/db/Repo.java"]),
    );
    graph.edges = vec![edge(
        &java,
        "ui",
        "src/ui/App.java",
        "db",
        Some("src/db/Repo.java"),
        9,
    )];
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  forbidden_dependencies:
    forbidden:
      - from: "src/ui/**"
        to: "src/db/**"
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "forbidden_dependencies");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("ui"));
    assert_eq!(findings[0].line, Some(9));
}

#[test]
fn max_types_per_package_counts_types_including_nested() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "export", "export", None, &["CsvReader.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "export",
            "CsvReader.java",
            "CsvReader",
            1,
            TypeKind::Class,
            TypeRole::Concrete,
        ),
    );
    let mut nested = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "ParseState",
        8,
        TypeKind::Enum,
        TypeRole::Concrete,
    );
    nested.is_nested = true;
    insert_type(&mut graph, nested);

    let pass = policies_from_values(&[("max_types_per_package", RuleValue::Number(2))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_types_per_package").is_empty());
    let fail = policies_from_values(&[("max_types_per_package", RuleValue::Number(1))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_types_per_package");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("export"));
}

#[test]
fn per_rule_exclude_globs_skip_matching_subjects() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "legacy",
            "legacy",
            None,
            &["A.java", "B.java", "C.java"],
        ),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width:
    max: 1
    exclude: ["legacy/**", "legacy"]
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "max_package_width").is_empty());
}

#[test]
fn python_public_entry_is_init_py() {
    let py = LanguageId::python();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&py, "app", "app", None, &["app/main.py"]),
    );
    insert_package(
        &mut graph,
        package(
            &py,
            "pkg",
            "pkg",
            None,
            &["pkg/__init__.py", "pkg/internal_impl.py"],
        ),
    );
    graph.edges = vec![edge(
        &py,
        "app",
        "app/main.py",
        "pkg",
        Some("pkg/internal_impl.py"),
        2,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
}

#[test]
fn rust_public_entries_are_lib_mod_and_main() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&rust, "app", "app", None, &["app/src/main.rs"]),
    );
    insert_package(
        &mut graph,
        package(
            &rust,
            "core",
            "core",
            None,
            &["core/src/lib.rs", "core/src/hidden.rs"],
        ),
    );
    graph.edges = vec![
        edge(
            &rust,
            "app",
            "app/src/main.rs",
            "core",
            Some("core/src/lib.rs"),
            1,
        ),
        edge(
            &rust,
            "app",
            "app/src/main.rs",
            "core",
            Some("core/src/hidden.rs"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(2));
}

#[test]
fn java_public_entries_are_types_in_the_package_root() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["app/Main.java"]),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "api",
            "api",
            None,
            &["api/Port.java", "api/nested/Helper.java"],
        ),
    );
    graph.edges = vec![
        edge(
            &java,
            "app",
            "app/Main.java",
            "api",
            Some("api/Port.java"),
            1,
        ),
        edge(
            &java,
            "app",
            "app/Main.java",
            "api",
            Some("api/nested/Helper.java"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(2));
}

#[test]
fn c_public_entries_are_headers_in_include_or_package_root() {
    let c = LanguageId::c();
    let mut graph = ArchGraph::default();
    insert_package(&mut graph, package(&c, "app", "app", None, &["app/main.c"]));
    insert_package(
        &mut graph,
        package(
            &c,
            "lib",
            "lib",
            None,
            &["lib/api.h", "lib/include/util.h", "lib/src/secret.h"],
        ),
    );
    graph.edges = vec![
        edge(&c, "app", "app/main.c", "lib", Some("lib/api.h"), 1),
        edge(
            &c,
            "app",
            "app/main.c",
            "lib",
            Some("lib/include/util.h"),
            2,
        ),
        edge(&c, "app", "app/main.c", "lib", Some("lib/src/secret.h"), 3),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(3));
}

#[test]
fn javascript_contracts_are_skipped_even_if_marked() {
    let js = LanguageId::javascript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&js, "src", "src", None, &["src/port.js"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &js,
            "src",
            "src/port.js",
            "Port",
            1,
            TypeKind::Interface,
            TypeRole::Contract,
        ),
    );
    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
    assert!(findings_for(evaluate(&graph, &policies), "min_interface_implementations").is_empty());
}

#[test]
fn hand_built_loaded_config_resolves_through_policy_index() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "wide", "wide", None, &["A.java", "B.java"]),
    );
    let policies = PolicyIndex::new(loaded_config({
        let mut rules = BTreeMap::new();
        rules.insert("max_package_width".into(), RuleValue::Number(1));
        rules
    }));
    let package = graph.packages.values().next().unwrap();
    let resolved = policies.for_package(package);
    assert_eq!(
        resolved.rule("max_package_width").unwrap().params.max,
        Some(1)
    );
    let findings = findings_for(evaluate(&graph, &policies), "max_package_width");
    assert_eq!(findings.len(), 1);
}
