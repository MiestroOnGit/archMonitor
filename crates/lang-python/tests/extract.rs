use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile, TypeKind};
use lang_python::PythonFrontend;
use std::fs;
use std::path::{Path, PathBuf};

fn source(path: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language: LanguageId::python(),
        contents: contents.to_string(),
    }
}

fn extract(files: Vec<SourceFile>) -> archmonitor_plugin_api::LanguageFacts {
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("/project/src"), PathBuf::from("src")],
        files: files.clone(),
        with_tests: false,
    };
    PythonFrontend.extract(&cx, &files).expect("extract")
}

fn fixture_root(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/python")
        .join(kind)
}

fn load_fixture(kind: &str) -> (ExtractContext, Vec<SourceFile>) {
    let root = fixture_root(kind);
    let mut files = Vec::new();
    walk_py(&root, &root, &mut files);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![root.join("src")],
        files: files.clone(),
        with_tests: false,
    };
    (cx, files)
}

fn walk_py(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            walk_py(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("py") {
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            out.push(SourceFile {
                path: path.clone(),
                relative_path: relative,
                language: LanguageId::python(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}

#[test]
fn frontend_keeps_python_identity() {
    let frontend = PythonFrontend;
    assert_eq!(frontend.id(), LanguageId::python());
    assert_eq!(frontend.file_extensions(), &["py"]);
}

#[test]
fn directory_packages_and_module_files() {
    let facts = extract(vec![
        source("src/shop/__init__.py", ""),
        source("src/shop/service.py", "VALUE = 1\n"),
        source("src/shop/adapters/memory.py", "VALUE = 2\n"),
    ]);
    let names: Vec<_> = facts.packages.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"src"));
    assert!(names.contains(&"src/shop"));
    assert!(names.contains(&"src/shop/adapters"));
    let shop = facts
        .packages
        .iter()
        .find(|p| p.name == "src/shop")
        .unwrap();
    assert_eq!(
        shop.parent.as_ref().map(|id| id.as_str()),
        Some("python:src")
    );
    assert!(shop
        .files
        .iter()
        .any(|f| f == Path::new("src/shop/service.py")));
}

#[test]
fn abc_and_protocol_are_contracts_and_bases_are_implementations() {
    let facts = extract(vec![
        source(
            "src/shop/ports.py",
            r#"
from abc import ABC, abstractmethod
from typing import Protocol

class OrderRepository(ABC):
    @abstractmethod
    def save(self, order):
        raise NotImplementedError

class Clock(Protocol):
    def now(self):
        ...
"#,
        ),
        source(
            "src/shop/adapters/memory.py",
            r#"
from shop.ports import OrderRepository, Clock

class MemoryOrders(OrderRepository):
    def save(self, order):
        return order

class SystemClock(Clock):
    def now(self):
        return 0
"#,
        ),
    ]);
    let repo = facts
        .types
        .iter()
        .find(|t| t.name == "OrderRepository")
        .unwrap();
    assert!(repo.is_contract);
    assert!(!repo.is_concrete);
    assert_eq!(repo.kind, TypeKind::AbstractClass);

    let clock = facts.types.iter().find(|t| t.name == "Clock").unwrap();
    assert!(clock.is_contract);
    assert_eq!(clock.kind, TypeKind::Interface);

    let memory = facts
        .types
        .iter()
        .find(|t| t.name == "MemoryOrders")
        .unwrap();
    assert!(memory.is_concrete);
    assert!(facts
        .implementations
        .iter()
        .any(|imp| { imp.implementor == memory.id && imp.contract == repo.id }));
}

#[test]
fn aliased_abc_import_is_detected() {
    let facts = extract(vec![source(
        "ports.py",
        r#"
from abc import ABC as Base
class Repo(Base):
    pass
"#,
    )]);
    let repo = facts.types.iter().find(|t| t.name == "Repo").unwrap();
    assert!(repo.is_contract);
}

#[test]
fn import_and_import_from_resolve_to_project_modules() {
    let facts = extract(vec![
        source("src/shop/__init__.py", ""),
        source("src/shop/ports.py", "class OrderRepository:\n    pass\n"),
        source(
            "src/shop/service.py",
            "import shop.ports\nfrom shop.ports import OrderRepository\n",
        ),
        source(
            "src/shop/adapters/memory.py",
            "from ..ports import OrderRepository\nfrom . import memory_support\n",
        ),
        source("src/shop/adapters/memory_support.py", "VALUE = 1\n"),
        source("src/shop/adapters/__init__.py", ""),
    ]);
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/shop/service.py")
            && e.to_file.as_deref() == Some(Path::new("src/shop/ports.py"))
    }));
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/shop/adapters/memory.py")
            && e.to_file.as_deref() == Some(Path::new("src/shop/ports.py"))
    }));
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/shop/adapters/memory.py")
            && e.to_file.as_deref() == Some(Path::new("src/shop/adapters/memory_support.py"))
    }));
}

#[test]
fn import_finds_a_file_whose_path_is_spelled_with_backslashes() {
    let facts = extract(vec![
        source("src\\shop\\ports.py", "class OrderRepository:\n    pass\n"),
        source(
            "src\\shop\\service.py",
            "import shop.ports\nfrom shop.ports import OrderRepository\n",
        ),
    ]);
    let targets: Vec<_> = facts.edges.iter().map(|e| e.to_file.as_deref()).collect();
    assert_eq!(targets, [Some(Path::new("src\\shop\\ports.py")); 2]);
}

#[test]
fn unresolved_and_external_imports_stay_unresolved() {
    let facts = extract(vec![source(
        "src/shop/service.py",
        "import os\nfrom shop.missing import Thing\nfrom not_a_project import lib\n",
    )]);
    assert!(facts.edges.is_empty());
    let os = facts.unresolved.iter().find(|u| u.target == "os").unwrap();
    assert!(os.external);
    let missing = facts
        .unresolved
        .iter()
        .find(|u| u.target == "shop.missing")
        .unwrap();
    assert!(!missing.external);
    let third = facts
        .unresolved
        .iter()
        .find(|u| u.target == "not_a_project")
        .unwrap();
    assert!(third.external);
}

#[test]
fn init_injection_excludes_self_and_cls() {
    let facts = extract(vec![source(
        "src/shop/service.py",
        r#"
class OrderService:
    def __init__(self, repo, clock, logger=None):
        self.repo = repo

class Factory:
    def __init__(cls, maker):
        pass
"#,
    )]);
    let service = facts
        .injections
        .iter()
        .find(|inj| inj.collaborators.iter().any(|c| c == "repo"))
        .unwrap();
    assert_eq!(service.collaborator_count, 3);
    assert_eq!(service.collaborators, vec!["repo", "clock", "logger"]);
    assert!(!service
        .collaborators
        .iter()
        .any(|c| c == "self" || c == "cls"));
}

#[test]
fn nested_classes_inside_class_or_function() {
    let facts = extract(vec![source(
        "src/shop/service.py",
        r#"
class Outer:
    class Inner:
        pass

def factory():
    class Local:
        pass
    return Local
"#,
    )]);
    let inner = facts.types.iter().find(|t| t.name == "Inner").unwrap();
    assert!(inner.is_nested);
    assert!(!inner.nested_in_function);
    assert_eq!(inner.qualified_name, "Outer.Inner");
    assert!(inner.parent_type.is_some());

    let local = facts.types.iter().find(|t| t.name == "Local").unwrap();
    assert!(local.is_nested);
    assert!(local.nested_in_function);
}

#[test]
fn partial_parse_recovers_facts() {
    let facts = extract(vec![source(
        "src/shop/broken.py",
        "class Good:\n    def __init__(self, dep):\n        pass\n\nclass Broken(\n",
    )]);
    assert!(facts
        .diagnostics
        .iter()
        .any(|d| d.file == Path::new("src/shop/broken.py")));
    assert!(facts.types.iter().any(|t| t.name == "Good"));
    assert!(facts
        .injections
        .iter()
        .any(|inj| inj.collaborators == vec!["dep"]));
}

#[test]
fn pass_fixture_extracts_architecture_facts() {
    let (cx, files) = load_fixture("pass");
    let facts = PythonFrontend.extract(&cx, &files).unwrap();
    assert!(facts.packages.iter().any(|p| p.name == "src/shop"));
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "OrderRepository" && t.is_contract));
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "MemoryOrders" && t.is_concrete));
    assert!(!facts.implementations.is_empty());
    assert!(facts.edges.iter().any(|e| {
        e.to_file
            .as_ref()
            .map(|p| p.ends_with("ports.py"))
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
        "src/app.py",
        "def work(n):\n    if n > 0 and n < 3:\n        return n\n    return 0\n",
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
    let facts = PythonFrontend.extract(&cx, &files).unwrap();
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
