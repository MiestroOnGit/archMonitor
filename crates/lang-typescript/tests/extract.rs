use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile, TypeKind};
use lang_typescript::TypeScriptFrontend;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempProject {
    root: PathBuf,
}

impl TempProject {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "archmonitor-ts-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn extract(&self, files: &[(&str, &str)]) -> archmonitor_plugin_api::LanguageFacts {
        let sources: Vec<SourceFile> = files
            .iter()
            .map(|(relative, contents)| {
                self.write(relative, contents);
                source_file(&self.root, relative, contents, LanguageId::typescript())
            })
            .collect();
        let cx = ExtractContext {
            project_root: self.root.clone(),
            roots: vec![PathBuf::from("src")],
            files: sources.clone(),
            with_tests: false,
        };
        TypeScriptFrontend.extract(&cx, &sources).unwrap()
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn source_file(root: &Path, relative: &str, contents: &str, language: LanguageId) -> SourceFile {
    SourceFile {
        path: root.join(relative),
        relative_path: PathBuf::from(relative),
        language,
        contents: contents.to_string(),
    }
}

#[test]
fn frontend_keeps_typescript_identity() {
    let frontend = TypeScriptFrontend;
    assert_eq!(frontend.id(), LanguageId::typescript());
    assert_eq!(
        frontend.file_extensions(),
        &["ts", "tsx", "mts", "cts", "vue", "svelte"]
    );
}

#[test]
fn packages_are_directories() {
    let project = TempProject::new();
    let facts = project.extract(&[
        ("src/api/watchlist.ts", "export const n = 1;\n"),
        ("src/lib/http.ts", "export const n = 2;\n"),
    ]);
    let names: Vec<_> = facts.packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert!(names.contains(&"src/api"));
    assert!(names.contains(&"src/lib"));
    assert!(names.contains(&"src"));
    let api = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "src/api")
        .unwrap();
    assert_eq!(api.parent.as_ref().unwrap().as_str(), "typescript:src");
}

#[test]
fn resolves_relative_extensionless_and_index_imports() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/app.ts",
            "import { load } from './api/watchlist';\nimport { client } from './api';\n",
        ),
        ("src/api/watchlist.ts", "export function load() {}\n"),
        ("src/api/index.ts", "export const client = 1;\n"),
    ]);
    let targets: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| {
            edge.to_file
                .as_ref()
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert!(targets.iter().any(|path| path == "src/api/watchlist.ts"));
    assert!(targets.iter().any(|path| path == "src/api/index.ts"));
    assert!(facts
        .unresolved
        .iter()
        .all(|item| item.external || item.target != "./missing"));
}

#[test]
fn resolves_tsconfig_path_aliases() {
    let project = TempProject::new();
    project.write(
        "tsconfig.json",
        r#"{
          // project aliases
          "compilerOptions": {
            "baseUrl": ".",
            "paths": {
              "$lib/*": ["src/lib/*"],
            },
          },
        }"#,
    );
    let facts = project.extract(&[
        (
            "src/app.ts",
            "import { helper } from '$lib/util';\nimport { missing } from './does-not-exist';\n",
        ),
        ("src/lib/util.ts", "export function helper() {}\n"),
    ]);
    assert!(facts.edges.iter().any(|edge| {
        edge.raw_target == "$lib/util"
            && edge
                .to_file
                .as_ref()
                .map(|path| path.to_string_lossy().replace('\\', "/") == "src/lib/util.ts")
                .unwrap_or(false)
    }));
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "./does-not-exist" && !item.external));
    assert!(!facts
        .edges
        .iter()
        .any(|edge| edge.raw_target == "./does-not-exist"));
}

#[test]
fn framework_aliases_that_are_not_project_files_are_external() {
    let project = TempProject::new();
    project.write(
        "tsconfig.json",
        r#"{
          "compilerOptions": {
            "baseUrl": ".",
            "paths": { "$lib/*": ["src/lib/*"] }
          }
        }"#,
    );
    let facts = project.extract(&[
        (
            "src/lib/http.ts",
            "import { navigating } from '$app/navigation';\nimport React from 'react';\n",
        ),
        ("src/lib/util.ts", "export const n = 1;\n"),
    ]);
    assert!(facts.edges.is_empty());
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "$app/navigation" && item.external));
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "react" && item.external));
}

#[test]
fn extracts_interfaces_abstract_classes_and_implements() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/contracts.ts",
            "export interface Store { get(): string }\nexport abstract class BaseStore { abstract get(): string }\n",
        ),
        (
            "src/memory.ts",
            "import { Store } from './contracts';\nexport class MemoryStore implements Store { get() { return 'x'; } }\n",
        ),
    ]);
    let store = facts
        .types
        .iter()
        .find(|ty| ty.name == "Store")
        .expect("interface");
    assert_eq!(store.kind, TypeKind::Interface);
    assert!(store.is_contract);
    assert!(!store.is_concrete);
    let base = facts
        .types
        .iter()
        .find(|ty| ty.name == "BaseStore")
        .expect("abstract class");
    assert_eq!(base.kind, TypeKind::AbstractClass);
    assert!(base.is_contract);
    let memory = facts
        .types
        .iter()
        .find(|ty| ty.name == "MemoryStore")
        .expect("class");
    assert!(memory.is_concrete);
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == memory.id && item.contract == store.id }));
}

#[test]
fn counts_constructor_injection() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/service.ts",
        "export class Service {\n  constructor(private repo: Repo, logger: Logger, flag: boolean) {}\n}\nclass Repo {}\nclass Logger {}\n",
    )]);
    let injection = facts
        .injections
        .iter()
        .find(|item| item.collaborator_count == 2)
        .expect("constructor injection");
    assert_eq!(injection.collaborators, vec!["Repo", "Logger"]);
}

#[test]
fn marks_nested_types_inside_class_namespace_and_function() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/nested.ts",
        r#"
export class Outer {
  inner() {
    class Local {}
  }
}
namespace Space {
  export class InsideNs {}
}
function host() {
  class FnLocal {}
}
"#,
    )]);
    let local = facts
        .types
        .iter()
        .find(|ty| ty.name == "Local")
        .expect("class nested");
    assert!(local.is_nested);
    let namespaced = facts
        .types
        .iter()
        .find(|ty| ty.name == "InsideNs")
        .expect("namespace nested");
    assert!(namespaced.is_nested);
    let fn_local = facts
        .types
        .iter()
        .find(|ty| ty.name == "FnLocal")
        .expect("function nested");
    assert!(fn_local.is_nested);
    assert!(fn_local.nested_in_function);
}

#[test]
fn parses_tsx_and_recovers_from_broken_files() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/view.tsx",
            "export class View { render() { return <div />; } }\n",
        ),
        (
            "src/broken.ts",
            "export class Broken { constructor(a: A { }\n",
        ),
    ]);
    assert!(facts.types.iter().any(|ty| ty.name == "View"));
    assert!(!facts.diagnostics.is_empty());
}

#[test]
fn fixture_pass_project_extracts() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/typescript/pass");
    if !root.exists() {
        return;
    }
    let files = read_ts_files(&root);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
        with_tests: false,
    };
    let facts = TypeScriptFrontend.extract(&cx, &files).unwrap();
    assert!(facts.packages.iter().any(|pkg| pkg.name.contains("src")));
    assert!(facts.types.iter().any(|ty| ty.is_contract));
    assert!(!facts.edges.is_empty());
}

fn read_ts_files(root: &Path) -> Vec<SourceFile> {
    let mut files = Vec::new();
    collect_ts(root, root, &mut files);
    files
}

fn collect_ts(root: &Path, dir: &Path, files: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_ts(root, &path, files);
            continue;
        }
        let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if ext == "ts" || ext == "tsx" {
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            files.push(SourceFile {
                path: path.clone(),
                relative_path: relative,
                language: LanguageId::typescript(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}

#[test]
fn empty_classes_are_not_anonymous_nested_types() {
    let project = TempProject::new();
    let facts = project.extract(&[("src/app.ts", "export class Outer {}\nclass Sibling {}\n")]);
    let names: Vec<_> = facts.types.iter().map(|ty| ty.name.as_str()).collect();
    assert_eq!(names, vec!["Outer", "Sibling"]);
    assert!(facts.types.iter().all(|ty| !ty.is_nested));
}

#[test]
fn extracts_function_metrics() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/app.ts",
        "function work(n: number) { if (n > 0 && n < 3) { return n; } return 0; }\n",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}
