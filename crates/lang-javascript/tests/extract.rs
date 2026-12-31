use archmonitor_plugin_api::{
    ExtractContext, LanguageFrontend, LanguageId, Site, SourceFile, SourceLinks,
};
use lang_javascript::JavaScriptFrontend;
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
            "archmonitor-js-{}-{}",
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
                source_file(&self.root, relative, contents)
            })
            .collect();
        let cx = ExtractContext {
            project_root: self.root.clone(),
            roots: vec![PathBuf::from("src")],
            files: sources.clone(),
            with_tests: false,
        };
        JavaScriptFrontend.extract(&cx, &sources).unwrap()
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn source_file(root: &Path, relative: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: root.join(relative),
        relative_path: PathBuf::from(relative),
        language: LanguageId::javascript(),
        contents: contents.to_string(),
    }
}

#[test]
fn frontend_keeps_javascript_identity() {
    let frontend = JavaScriptFrontend;
    assert_eq!(frontend.id(), LanguageId::javascript());
    assert_eq!(frontend.file_extensions(), &["js", "jsx", "mjs", "cjs"]);
}

#[test]
fn packages_are_directories() {
    let project = TempProject::new();
    let facts = project.extract(&[
        ("src/api/watchlist.js", "export const n = 1;\n"),
        ("src/lib/http.js", "export const n = 2;\n"),
    ]);
    let names: Vec<_> = facts.packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert!(names.contains(&"src/api"));
    assert!(names.contains(&"src/lib"));
}

#[test]
fn resolves_es_and_cjs_imports() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/app.js",
            "import { load } from './api/watchlist';\nimport { client } from './api';\n",
        ),
        (
            "src/legacy.cjs",
            "const util = require('./lib/util');\nmodule.exports = util;\n",
        ),
        ("src/api/watchlist.js", "export function load() {}\n"),
        ("src/api/index.js", "export const client = 1;\n"),
        ("src/lib/util.js", "module.exports = { n: 1 };\n"),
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
    assert!(targets.iter().any(|path| path == "src/api/watchlist.js"));
    assert!(targets.iter().any(|path| path == "src/api/index.js"));
    assert!(targets.iter().any(|path| path == "src/lib/util.js"));
}

#[test]
fn resolves_jsconfig_aliases_and_keeps_missing_relative_unresolved() {
    let project = TempProject::new();
    project.write(
        "jsconfig.json",
        r#"{
          "compilerOptions": {
            "baseUrl": ".",
            "paths": { "$lib/*": ["src/lib/*"] }
          }
        }"#,
    );
    let facts = project.extract(&[
        (
            "src/app.js",
            "import { helper } from '$lib/util';\nconst missing = require('./nope');\n",
        ),
        ("src/lib/util.js", "export function helper() {}\n"),
    ]);
    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.raw_target == "$lib/util"));
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "./nope" && !item.external));
    assert!(!facts.edges.iter().any(|edge| edge.raw_target == "./nope"));
}

#[test]
fn a_comment_before_the_module_name_keeps_the_import() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/router.js",
            "const about = () => import(/* webpackChunkName: \"about\" */ './views/about');\nconst old = require(/* not bundled */ './views/old');\nconst home = () => import(\n  // The start page.\n  './views/home'\n);\nconst named = (name) => require(/* by name */ name);\n",
        ),
        ("src/views/about.js", "export default {};\n"),
        ("src/views/old.js", "module.exports = {};\n"),
        ("src/views/home.js", "export default {};\n"),
    ]);
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
    let targets: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| (edge.line, edge.raw_target.as_str()))
        .collect();
    let expected = [
        (1, "./views/about"),
        (2, "./views/old"),
        (5, "./views/home"),
    ];
    assert_eq!(targets, expected);
}

#[test]
fn a_jsconfig_with_a_byte_order_mark_is_read() {
    let project = TempProject::new();
    project.write(
        "jsconfig.json",
        "\u{feff}{ \"compilerOptions\": { \"paths\": { \"@lib/*\": [\"src/lib/*\"] } } }",
    );
    let facts = project.extract(&[
        ("src/app.js", "import { helper } from '@lib/util';\n"),
        ("src/lib/util.js", "export function helper() {}\n"),
    ]);
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
    assert_eq!(facts.edges[0].raw_target, "@lib/util");
}

#[test]
fn framework_aliases_are_external() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/http.js",
        "import { navigating } from '$app/navigation';\nimport fs from 'fs';\n",
    )]);
    assert!(facts.edges.is_empty());
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "$app/navigation" && item.external));
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target == "fs" && item.external));
}

#[test]
fn counts_constructor_injection_and_nested_types() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/service.js",
        r#"
export class Service {
  constructor(repo, logger) {}
  run() {
    class Inner {}
  }
}
function host() {
  class Local {}
}
"#,
    )]);
    let service = facts.types.iter().find(|ty| ty.name == "Service").unwrap();
    assert!(service.is_concrete);
    assert!(!service.is_contract);
    let injection = facts
        .injections
        .iter()
        .find(|item| item.type_id == service.id)
        .unwrap();
    assert_eq!(injection.collaborator_count, 2);
    let inner = facts.types.iter().find(|ty| ty.name == "Inner").unwrap();
    assert!(inner.is_nested);
    let local = facts.types.iter().find(|ty| ty.name == "Local").unwrap();
    assert!(local.is_nested);
    assert!(local.nested_in_function);
}

#[test]
fn parses_jsx_and_recovers_from_broken_files() {
    let project = TempProject::new();
    let facts = project.extract(&[
        (
            "src/view.jsx",
            "export class View { render() { return <div />; } }\n",
        ),
        ("src/broken.js", "export class Broken { constructor(a { }\n"),
    ]);
    assert!(facts.types.iter().any(|ty| ty.name == "View"));
    assert!(!facts.diagnostics.is_empty());
}

#[test]
fn fixture_pass_project_extracts() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/javascript/pass");
    if !root.exists() {
        return;
    }
    let files = read_js_files(&root);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
        with_tests: false,
    };
    let facts = JavaScriptFrontend.extract(&cx, &files).unwrap();
    assert!(!facts.packages.is_empty());
    assert!(!facts.edges.is_empty());
}

fn read_js_files(root: &Path) -> Vec<SourceFile> {
    let mut files = Vec::new();
    collect_js(root, root, &mut files);
    files
}

fn collect_js(root: &Path, dir: &Path, files: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_js(root, &path, files);
            continue;
        }
        let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if matches!(ext, "js" | "jsx" | "mjs" | "cjs") {
            files.push(SourceFile {
                path: path.clone(),
                relative_path: path.strip_prefix(root).unwrap().to_path_buf(),
                language: LanguageId::javascript(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}

#[test]
fn empty_classes_are_not_anonymous_nested_types() {
    let project = TempProject::new();
    let facts = project.extract(&[("src/app.js", "export class Outer {}\nclass Sibling {}\n")]);
    let names: Vec<_> = facts.types.iter().map(|ty| ty.name.as_str()).collect();
    assert_eq!(names, vec!["Outer", "Sibling"]);
    assert!(facts.types.iter().all(|ty| !ty.is_nested));
}

#[test]
fn extracts_function_metrics() {
    let project = TempProject::new();
    let facts = project.extract(&[(
        "src/app.js",
        "function work(n) { if (n > 0 && n < 3) { return n; } return 0; }\n",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

struct Modules;

impl SourceLinks for Modules {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        assert_eq!(site.file, Path::new("src/orders.js"));
        match &APP[site.bytes.clone()] {
            "\"./common\"" | "'./common'" | "'#common'" => Some("generated/common/index.js".into()),
            "'./missing'" => Some("other/missing.js".into()),
            "'./unknown'" => None,
            _ => panic!("only unresolved project specifiers need links"),
        }
    }

    fn definition(&self, _: &Site) -> Option<Site> {
        panic!("a named export does not identify a module")
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        Vec::new()
    }
}

const APP: &str = r#"import { run } from "./common";
export { run } from '../generated/common';
const action = require('./common');
import 'react';
import './missing';
import './unknown';
import '#common';
"#;

#[test]
fn only_a_quoted_specifier_with_a_discovered_target_repairs_a_project_import() {
    let root = Path::new("/project");
    let cx = ExtractContext {
        project_root: root.to_path_buf(),
        roots: vec![],
        files: vec![
            source_file(root, "src/orders.js", APP),
            source_file(
                root,
                "generated/common/index.js",
                "export function run() {}",
            ),
        ],
        with_tests: false,
    };
    let facts = JavaScriptFrontend
        .extract_with_links(&cx, &cx.files, &Modules)
        .unwrap();
    let edges: Vec<_> = facts
        .edges
        .iter()
        .map(|e| (e.line, e.raw_target.as_str()))
        .collect();
    assert_eq!(
        edges,
        [
            (1, "./common"),
            (2, "../generated/common"),
            (3, "./common"),
            (7, "#common")
        ]
    );
    assert!(facts
        .edges
        .iter()
        .all(|e| e.to_package.as_str() == "javascript:generated/common"));
    let missing: Vec<_> = facts
        .unresolved
        .iter()
        .map(|u| (u.target.as_str(), u.external))
        .collect();
    assert_eq!(
        missing,
        [("react", true), ("./missing", false), ("./unknown", false)]
    );
}
