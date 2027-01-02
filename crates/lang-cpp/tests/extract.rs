#[path = "extract/links.rs"]
mod links;

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile, TypeKind};
use lang_cpp::CppFrontend;
use std::fs;
use std::path::{Path, PathBuf};

fn source(path: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language: LanguageId::cpp(),
        contents: contents.to_string(),
    }
}

fn extract(files: Vec<SourceFile>) -> archmonitor_plugin_api::LanguageFacts {
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("/project")],
        files: files.clone(),
        with_tests: false,
    };
    CppFrontend.extract(&cx, &files).expect("extract")
}

fn fixture_root(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/cpp")
        .join(kind)
}

fn load_fixture(kind: &str) -> (ExtractContext, Vec<SourceFile>) {
    let root = fixture_root(kind);
    let mut files = Vec::new();
    walk_sources(&root, &root, &mut files);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![root.join("src"), root.join("include")],
        files: files.clone(),
        with_tests: false,
    };
    (cx, files)
}

fn walk_sources(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            walk_sources(root, &path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("cc" | "cpp" | "cxx" | "cppm" | "ixx" | "hpp" | "hh" | "hxx" | "h")
        ) {
            out.push(SourceFile {
                path: path.clone(),
                relative_path: path.strip_prefix(root).unwrap().to_path_buf(),
                language: LanguageId::cpp(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}

#[test]
fn frontend_keeps_cpp_identity_and_headers() {
    let frontend = CppFrontend;
    assert_eq!(frontend.id(), LanguageId::cpp());
    assert_eq!(
        frontend.file_extensions(),
        &["cc", "cpp", "cxx", "cppm", "ixx", "hpp", "hh", "hxx", "h"]
    );
}

#[test]
fn directory_packages_without_requiring_namespaces() {
    let facts = extract(vec![
        source(
            "src/app/store.cpp",
            "class Store { public: void save() {} };\n",
        ),
        source(
            "include/app/store.hpp",
            "class Store { public: void save(); };\n",
        ),
    ]);
    assert!(facts.packages.iter().any(|p| p.name == "src/app"));
    assert!(facts.packages.iter().any(|p| p.name == "include/app"));
    assert!(facts.types.iter().any(|t| t.name == "Store"));
}

#[test]
fn namespaces_are_optional_and_recorded_on_types() {
    let facts = extract(vec![source(
        "src/app/store.cpp",
        "namespace shop { class Store { public: void save() {} }; }\n",
    )]);
    let store = facts.types.iter().find(|t| t.name == "Store").unwrap();
    assert_eq!(store.qualified_name, "shop::Store");
}

#[test]
fn abstract_classes_are_contracts_and_bases_are_implementations() {
    let facts = extract(vec![
        source(
            "include/app/store.hpp",
            r#"
class Store {
public:
    virtual ~Store() = default;
    virtual void save() = 0;
};
"#,
        ),
        source(
            "src/app/memory.cpp",
            r#"
#include "app/store.hpp"
class MemoryStore : public Store {
public:
    void save() override {}
};
"#,
        ),
    ]);
    let store = facts.types.iter().find(|t| t.name == "Store").unwrap();
    assert!(store.is_contract);
    assert!(!store.is_concrete);
    assert_eq!(store.kind, TypeKind::AbstractClass);
    let memory = facts
        .types
        .iter()
        .find(|t| t.name == "MemoryStore")
        .unwrap();
    assert!(memory.is_concrete);
    assert!(facts
        .implementations
        .iter()
        .any(|imp| imp.implementor == memory.id && imp.contract == store.id));
}

#[test]
fn include_edges_resolve_relatively_and_by_suffix() {
    let facts = extract(vec![
        source(
            "src/app/memory.cpp",
            "#include \"memory.hpp\"\n#include \"app/store.hpp\"\n",
        ),
        source("src/app/memory.hpp", "class MemoryStore {};\n"),
        source("include/app/store.hpp", "class Store {};\n"),
    ]);
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/app/memory.cpp")
            && e.to_file.as_deref() == Some(Path::new("src/app/memory.hpp"))
    }));
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/app/memory.cpp")
            && e.to_file.as_deref() == Some(Path::new("include/app/store.hpp"))
    }));
}

#[test]
fn constructor_injection_counts_collaborators() {
    let facts = extract(vec![source(
        "include/app/service.hpp",
        r#"
class Store;
class Clock;
class Service {
public:
    Service(Store* store, Clock* clock);
};
"#,
    )]);
    let injection = facts
        .injections
        .iter()
        .find(|inj| inj.collaborator_count == 2)
        .expect("constructor injection");
    assert_eq!(injection.collaborators, vec!["Store", "Clock"]);
}

#[test]
fn injections_come_in_source_order_on_every_run() {
    let services: String = (0..40)
        .map(|n| format!("class Svc{n} {{ public: Svc{n}(Repo& r, Bus& b); Svc{n}(Repo& r); }};\n"))
        .collect();
    let header = format!("class Repo;\nclass Bus;\n{services}");
    let files = vec![source("include/app/services.hpp", &header)];
    let first = extract(files.clone());
    let lines: Vec<u32> = first.injections.iter().map(|inj| inj.line).collect();
    assert_eq!(lines.len(), 80);
    assert!(lines.is_sorted(), "{lines:?}");
    for _ in 0..5 {
        assert_eq!(extract(files.clone()), first);
    }
}

#[test]
fn a_constructor_body_replaces_the_declarations_of_its_class() {
    let facts = extract(vec![
        source(
            "include/app/service.hpp",
            "class Service { public: Service(Store* store, Clock* clock); Service(); };\nclass Other { public: Other(Store* store); };\n",
        ),
        source(
            "src/app/service.cpp",
            "#include \"app/service.hpp\"\nService::Service(Store* store, Clock* clock) {}\n",
        ),
    ]);
    let found = facts.injections.iter();
    let found: Vec<_> = found
        .map(|inj| (inj.file.to_str().unwrap(), inj.line, inj.collaborator_count))
        .collect();
    assert_eq!(
        found,
        [
            ("include/app/service.hpp", 2, 1),
            ("src/app/service.cpp", 2, 2)
        ]
    );
}

#[test]
fn nested_classes_structs_and_unions() {
    let facts = extract(vec![source(
        "src/app/model.cpp",
        r#"
class Outer {
    class Inner {};
    struct Record { int id; };
    union Value { int i; float f; };
};

void factory() {
    class Local {};
}
"#,
    )]);
    let inner = facts.types.iter().find(|t| t.name == "Inner").unwrap();
    assert!(inner.is_nested);
    assert_eq!(inner.qualified_name, "Outer::Inner");
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "Record" && t.is_nested));
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "Value" && t.kind == TypeKind::Union && t.is_nested));
    let local = facts.types.iter().find(|t| t.name == "Local").unwrap();
    assert!(local.nested_in_function);
}

#[test]
fn header_files_are_accepted() {
    let facts = extract(vec![source(
        "include/app/api.h",
        "class Api { public: Api(Store* store); };\n",
    )]);
    assert!(facts.types.iter().any(|t| t.name == "Api"));
    assert!(facts
        .injections
        .iter()
        .any(|inj| inj.collaborator_count == 1));
}

#[test]
fn unresolved_and_external_includes() {
    let facts = extract(vec![source(
        "src/main.cpp",
        "#include <vector>\n#include \"missing/header.hpp\"\n",
    )]);
    assert!(facts.edges.is_empty());
    assert!(facts
        .unresolved
        .iter()
        .any(|u| u.target == "vector" && u.external));
    assert!(facts
        .unresolved
        .iter()
        .any(|u| u.target == "missing/header.hpp" && !u.external));
}

#[test]
fn partial_parse_recovers_facts() {
    let facts = extract(vec![source(
        "src/broken.cpp",
        "class Good { public: Good(int dep) {} };\nclass Broken {\n",
    )]);
    assert!(facts
        .diagnostics
        .iter()
        .any(|d| d.file == Path::new("src/broken.cpp")));
    assert!(facts.types.iter().any(|t| t.name == "Good"));
}

#[test]
fn pass_fixture_extracts_architecture_facts() {
    let (cx, files) = load_fixture("pass");
    let facts = CppFrontend.extract(&cx, &files).unwrap();
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "Store" && t.is_contract));
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "MemoryStore" && t.is_concrete));
    assert!(!facts.implementations.is_empty());
    assert!(facts.edges.iter().any(|e| {
        e.to_file
            .as_ref()
            .map(|p| p.ends_with("store.hpp"))
            .unwrap_or(false)
    }));
    assert!(facts
        .injections
        .iter()
        .any(|inj| inj.collaborator_count == 2));
}

#[test]
fn extracts_function_metrics() {
    let facts = extract(vec![source(
        "src/app.cpp",
        "int work(int n) { if (n > 0 && n < 3) { return n; } return 0; }\n",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

#[test]
fn fail_fixture_records_nested_injection_and_unresolved() {
    let (cx, files) = load_fixture("fail");
    let facts = CppFrontend.extract(&cx, &files).unwrap();
    assert!(facts.types.iter().any(|t| t.is_nested));
    assert!(facts
        .injections
        .iter()
        .any(|inj| inj.collaborator_count >= 9));
    assert!(facts
        .unresolved
        .iter()
        .any(|u| u.target.contains("missing")));
}
