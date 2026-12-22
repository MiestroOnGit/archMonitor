use archmonitor_core::merge_graph;
use archmonitor_plugin_api::{
    EdgeFact, ImplementationFact, InjectionFact, InjectionSite, LanguageFacts, LanguageId,
    PackageFact, PackageId, ParseDiagnostic, TypeFact, TypeId, TypeKind, UnresolvedDependency,
};
use std::path::PathBuf;

fn package(
    language: &LanguageId,
    name: &str,
    parent: Option<PackageId>,
    files: &[&str],
) -> PackageFact {
    PackageFact {
        id: PackageId::new(language, name),
        name: name.into(),
        language: language.clone(),
        path: PathBuf::from(name),
        parent,
        files: files.iter().map(PathBuf::from).collect(),
    }
}

fn java_type_a(java: &LanguageId) -> TypeFact {
    TypeFact {
        id: TypeId::new(java, "A.java", "A", 1),
        name: "A".into(),
        qualified_name: "A".into(),
        package_id: PackageId::new(java, "com.example"),
        file: PathBuf::from("A.java"),
        line: 1,
        kind: TypeKind::Class,
        parent_type: None,
        is_contract: false,
        is_concrete: true,
        is_nested: false,
        nested_in_function: false,
        is_static_nested: false,
    }
}

fn fill_java_facts(java_facts: &mut LanguageFacts, java: &LanguageId) {
    java_facts.packages = vec![
        package(java, "com.example", None, &["A.java"]),
        package(
            java,
            "com.example.internal",
            Some(PackageId::new(java, "com.example")),
            &["B.java"],
        ),
    ];
    java_facts.types = vec![java_type_a(java)];
    java_facts.edges = vec![EdgeFact {
        from_package: PackageId::new(java, "com.example"),
        from_file: PathBuf::from("A.java"),
        to_package: PackageId::new(java, "com.example.internal"),
        to_file: Some(PathBuf::from("B.java")),
        line: 3,
        raw_target: "com.example.internal.B".into(),
        in_test: false,
        type_only: false,
    }];
    java_facts.implementations = vec![ImplementationFact {
        implementor: TypeId::new(java, "A.java", "A", 1),
        contract: TypeId::new(java, "Port.java", "Port", 1),
        file: PathBuf::from("A.java"),
        line: 1,
    }];
    java_facts.injections = vec![InjectionFact {
        type_id: TypeId::new(java, "A.java", "A", 1),
        site: InjectionSite::Constructor,
        collaborator_count: 1,
        collaborators: vec!["Port".into()],
        file: PathBuf::from("A.java"),
        line: 4,
    }];
    java_facts.unresolved = vec![UnresolvedDependency {
        from_package: Some(PackageId::new(java, "com.example")),
        from_file: PathBuf::from("A.java"),
        line: 2,
        target: "java.util.List".into(),
        external: true,
        in_test: false,
    }];
    java_facts.diagnostics = vec![ParseDiagnostic {
        file: PathBuf::from("A.java"),
        line: Some(10),
        message: "recovered".into(),
    }];
}

fn assert_merged_java_graph(graph: &archmonitor_core::ArchGraph, java: &LanguageId) {
    assert_eq!(graph.packages.len(), 3);
    assert_eq!(graph.types.len(), 1);
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.implementations.len(), 1);
    assert_eq!(graph.injections.len(), 1);
    assert_eq!(graph.unresolved.len(), 1);
    assert_eq!(graph.diagnostics.len(), 1);

    let parent = graph
        .packages
        .get(&PackageId::new(java, "com.example"))
        .unwrap();
    assert_eq!(
        parent.children,
        vec![PackageId::new(java, "com.example.internal")]
    );
    assert_eq!(
        graph.types.values().next().unwrap().language,
        LanguageId::java()
    );
}

#[test]
fn merge_graph_combines_languages_and_fills_children() {
    let java = LanguageId::java();
    let ts = LanguageId::typescript();

    let mut java_facts = LanguageFacts::new(java.clone());
    fill_java_facts(&mut java_facts, &java);

    let mut ts_facts = LanguageFacts::new(ts.clone());
    ts_facts.packages = vec![package(&ts, "src/api", None, &["src/api/index.ts"])];

    let graph = merge_graph(&[java_facts, ts_facts]);
    assert_merged_java_graph(&graph, &java);
}

#[test]
fn merge_graph_unions_files_for_duplicate_packages() {
    let java = LanguageId::java();
    let mut first = LanguageFacts::new(java.clone());
    first.packages = vec![package(&java, "com.example", None, &["A.java"])];
    let mut second = LanguageFacts::new(java.clone());
    second.packages = vec![package(&java, "com.example", None, &["B.java"])];
    let graph = merge_graph(&[first, second]);
    let pkg = graph
        .packages
        .get(&PackageId::new(&java, "com.example"))
        .unwrap();
    assert_eq!(pkg.files.len(), 2);
}
