use archmonitor_plugin_api::{
    slash_path, ExtractContext, LanguageFrontend, LanguageId, SourceFile, TypeKind,
};
use lang_rust::RustFrontend;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fixture_root(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rust")
        .join(name)
}

struct TempProject {
    root: PathBuf,
}

impl TempProject {
    fn new() -> Self {
        let base = std::env::var("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("archmonitor-lang-rust"));
        let dir = base.join(format!(
            "case-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        Self { root: dir }
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent dir");
    }
    fs::write(path, contents).expect("write file");
}

fn load_project(root: &Path) -> (ExtractContext, Vec<SourceFile>) {
    let mut files = Vec::new();
    walk_rs(root, root, &mut files);
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let cx = ExtractContext {
        project_root: root.to_path_buf(),
        roots: vec![root.to_path_buf()],
        files: files.clone(),
    };
    (cx, files)
}

fn walk_rs(root: &Path, dir: &Path, files: &mut Vec<SourceFile>) {
    let entries = fs::read_dir(dir).expect("read dir");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            if name == "target" {
                continue;
            }
            walk_rs(root, &path, files);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        files.push(SourceFile {
            path: path.clone(),
            relative_path: PathBuf::from(slash_path(&relative)),
            language: LanguageId::rust(),
            contents: fs::read_to_string(&path).expect("read source"),
        });
    }
}

fn extract_root(root: &Path) -> archmonitor_plugin_api::LanguageFacts {
    let (cx, files) = load_project(root);
    RustFrontend
        .extract(&cx, &files)
        .expect("extract rust facts")
}

fn write_crate(root: &Path, name: &str, files: &[(&str, &str)]) {
    write_file(
        root,
        "Cargo.toml",
        &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    );
    for (relative, contents) in files {
        write_file(root, relative, contents);
    }
}

#[test]
fn frontend_keeps_rust_id_and_rs_extension() {
    let frontend = RustFrontend;
    assert_eq!(frontend.id(), LanguageId::rust());
    assert_eq!(frontend.file_extensions(), &["rs"]);
}

#[test]
fn resolves_use_and_mod_edges_including_crate_super_self() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "demo",
        &[
            (
                "src/lib.rs",
                r#"
mod api;
mod english;
use english::English;
use crate::api::handlers::Handler;
"#,
            ),
            (
                "src/english.rs",
                r#"
use crate::Greeter;
pub struct English;
"#,
            ),
            (
                "src/api/mod.rs",
                r#"
pub mod handlers;
use self::handlers::Handler;
"#,
            ),
            (
                "src/api/handlers.rs",
                r#"
use super::super::english::English;
use crate::api::handlers;
pub struct Handler;
"#,
            ),
        ],
    );
    write_file(
        &root,
        "src/lib.rs",
        r#"
mod api;
mod english;
pub trait Greeter {}
use english::English;
use crate::api::handlers::Handler;
"#,
    );

    let facts = extract_root(&root);
    let packages: Vec<_> = facts.packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert!(packages.contains(&"demo"), "packages: {packages:?}");
    assert!(
        packages.contains(&"demo::english"),
        "packages: {packages:?}"
    );
    assert!(packages.contains(&"demo::api"), "packages: {packages:?}");
    assert!(
        packages.contains(&"demo::api::handlers"),
        "packages: {packages:?}"
    );

    let edges: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| {
            (
                edge.from_package.as_str().to_string(),
                edge.to_package.as_str().to_string(),
                edge.raw_target.clone(),
            )
        })
        .collect();

    assert!(
        facts.edges.iter().any(|edge| {
            edge.from_package.as_str() == "rust:demo"
                && edge.to_package.as_str() == "rust:demo::english"
                && edge.raw_target == "mod english"
        }),
        "missing mod english edge: {edges:?}"
    );
    assert!(
        facts.edges.iter().any(|edge| {
            edge.from_package.as_str() == "rust:demo"
                && edge.to_package.as_str() == "rust:demo::english"
                && edge.raw_target.contains("english::English")
        }),
        "missing use english::English edge: {edges:?}"
    );
    assert!(
        facts.edges.iter().any(|edge| {
            edge.from_package.as_str() == "rust:demo::english"
                && edge.to_package.as_str() == "rust:demo"
                && edge.raw_target.contains("crate::Greeter")
        }),
        "missing crate::Greeter edge: {edges:?}"
    );
    assert!(
        facts.edges.iter().any(|edge| {
            edge.from_package.as_str() == "rust:demo::api"
                && edge.to_package.as_str() == "rust:demo::api::handlers"
        }),
        "missing self:: handlers edge: {edges:?}"
    );
    assert!(
        facts.edges.iter().any(|edge| {
            edge.from_package.as_str() == "rust:demo::api::handlers"
                && edge.to_package.as_str() == "rust:demo::english"
                && edge.raw_target.contains("super::super::english::English")
        }),
        "missing super::super edge: {edges:?}"
    );
}

#[test]
fn extracts_traits_as_contracts_and_impls_as_implementations() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub trait Greeter {
    fn greet(&self) -> String;
}

pub struct English;

impl English {
    pub fn new() -> Self { Self }
}

impl Greeter for English {
    fn greet(&self) -> String { "hi".into() }
}

pub struct French;
impl Greeter for French {
    fn greet(&self) -> String { "salut".into() }
}
"#,
        )],
    );

    let facts = extract_root(&root);
    let greeter = facts
        .types
        .iter()
        .find(|ty| ty.name == "Greeter")
        .expect("Greeter trait");
    assert_eq!(greeter.kind, TypeKind::Trait);
    assert!(greeter.is_contract);
    assert!(!greeter.is_concrete);

    let english = facts
        .types
        .iter()
        .find(|ty| ty.name == "English")
        .expect("English struct");
    assert_eq!(english.kind, TypeKind::Struct);
    assert!(english.is_concrete);

    assert_eq!(facts.implementations.len(), 2);
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.contract == greeter.id && item.implementor == english.id }));
}

#[test]
fn counts_new_and_from_injection_and_ignores_struct_fields() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Repo;
pub struct Clock;
pub struct Service {
    repo: Repo,
    clock: Clock,
}

impl Service {
    pub fn new(repo: Repo, clock: Clock) -> Self {
        Self { repo, clock }
    }

    pub fn from_parts(repo: Repo) -> Self {
        Self { repo, clock: Clock }
    }

    pub fn helper(extra: Repo) {
        let _ = extra;
    }
}
"#,
        )],
    );

    let facts = extract_root(&root);
    let service = facts
        .types
        .iter()
        .find(|ty| ty.name == "Service")
        .expect("Service");
    let injections: Vec<_> = facts
        .injections
        .iter()
        .filter(|item| item.type_id == service.id)
        .collect();
    assert_eq!(injections.len(), 2, "injections: {injections:?}");
    assert!(injections.iter().any(|item| item.collaborator_count == 2));
    assert!(injections.iter().any(|item| item.collaborator_count == 1));
    assert!(injections
        .iter()
        .all(|item| item.collaborator_count != 0 || item.collaborators.is_empty()));
}

#[test]
fn nested_types_inside_functions_and_impls_are_nested() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Outer;

impl Outer {
    pub fn build() {
        struct LocalHelper;
        enum LocalState { Ready }
    }
}

pub fn free() {
    struct FunctionLocal;
}

mod inner {
    pub struct Packaged;
}
"#,
        )],
    );

    let facts = extract_root(&root);
    let local = facts
        .types
        .iter()
        .find(|ty| ty.name == "LocalHelper")
        .expect("LocalHelper");
    assert!(local.is_nested);
    assert!(local.nested_in_function);

    let state = facts
        .types
        .iter()
        .find(|ty| ty.name == "LocalState")
        .expect("LocalState");
    assert!(state.is_nested);
    assert_eq!(state.kind, TypeKind::Enum);

    let function_local = facts
        .types
        .iter()
        .find(|ty| ty.name == "FunctionLocal")
        .expect("FunctionLocal");
    assert!(function_local.is_nested);
    assert!(function_local.nested_in_function);

    let packaged = facts
        .types
        .iter()
        .find(|ty| ty.name == "Packaged")
        .expect("Packaged");
    assert!(!packaged.is_nested);
    assert!(
        facts.packages.iter().any(|pkg| pkg.name == "demo::inner"),
        "nested modules are packages"
    );
}

#[test]
fn partial_parse_recovers_facts() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Good;
pub trait Contract {}
impl Contract for Good {}
fn broken( {
"#,
        )],
    );

    let facts = extract_root(&root);
    assert!(
        facts.types.iter().any(|ty| ty.name == "Good"),
        "recovered types: {:?}",
        facts.types
    );
    assert!(facts.types.iter().any(|ty| ty.name == "Contract"));
    assert!(!facts.implementations.is_empty());
    assert!(!facts.diagnostics.is_empty());
}

#[test]
fn pass_fixture_extracts_workspace_crates() {
    let root = fixture_root("pass");
    let facts = extract_root(&root);
    assert!(facts.packages.iter().any(|pkg| pkg.name == "greeter"));
    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "greeter::english"));
    assert!(facts.packages.iter().any(|pkg| pkg.name == "app"));
    assert!(facts
        .types
        .iter()
        .any(|ty| ty.name == "Greeter" && ty.is_contract));
    assert!(facts.implementations.iter().any(|item| {
        facts
            .types
            .iter()
            .any(|ty| ty.id == item.contract && ty.name == "Greeter")
    }));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:app" && edge.to_package.as_str() == "rust:greeter"
    }));
    assert!(facts
        .injections
        .iter()
        .any(|item| item.collaborator_count == 1));
}

#[test]
fn fail_fixture_extracts_rule_inputs() {
    let root = fixture_root("fail");
    let facts = extract_root(&root);
    let orphan = facts
        .types
        .iter()
        .find(|ty| ty.name == "Orphan")
        .expect("Orphan trait");
    assert!(orphan.is_contract);
    assert!(
        facts
            .implementations
            .iter()
            .all(|item| item.contract != orphan.id),
        "Orphan should have no implementations"
    );
    assert!(facts
        .injections
        .iter()
        .any(|item| item.collaborator_count == 9));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:failing::cycle_a"
            && edge.to_package.as_str() == "rust:failing::cycle_b"
    }));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:failing::cycle_b"
            && edge.to_package.as_str() == "rust:failing::cycle_a"
    }));
}

#[test]
fn extracts_function_metrics() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "metrics",
        &[(
            "src/lib.rs",
            "pub fn work(n: i32) -> i32 { if n > 0 && n < 3 { n } else { 0 } }\n",
        )],
    );
    let facts = extract_root(&project.root);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}
