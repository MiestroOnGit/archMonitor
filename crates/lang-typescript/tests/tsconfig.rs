//! Path aliases that a tsconfig declares, inherits, or finds in a referenced config.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile,
};
use lang_typescript::TypeScriptFrontend;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

const LIB_ALIAS: &str = r#"{ "compilerOptions": { "paths": { "@lib/*": ["src/lib/*"] } } }"#;

/// Writes every file to a new directory and reads those that end in `.ts`.
fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    let root = std::env::temp_dir().join(format!(
        "archmonitor-tsconfig-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut sources = Vec::new();
    for (relative, contents) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        if relative.ends_with(".ts") {
            sources.push(SourceFile {
                path,
                relative_path: PathBuf::from(relative),
                language: LanguageId::typescript(),
                contents: contents.to_string(),
            });
        }
    }
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: Vec::new(),
        files: sources.clone(),
    };
    let facts = TypeScriptFrontend.extract(&cx, &sources).unwrap();
    let _ = fs::remove_dir_all(&root);
    facts
}

/// The file that each import resolved to, or how it was left.
fn imports(facts: &LanguageFacts) -> Vec<(String, String)> {
    let slashes = |path: &PathBuf| path.to_string_lossy().replace('\\', "/");
    let edges = facts.edges.iter().map(|edge| {
        let target = edge.to_file.as_ref().map(slashes).unwrap_or_default();
        (edge.raw_target.clone(), target)
    });
    let unresolved = facts.unresolved.iter().map(|item| {
        let state = if item.external {
            "external"
        } else {
            "unresolved"
        };
        (item.target.clone(), state.to_string())
    });
    let mut all: Vec<_> = edges.chain(unresolved).collect();
    all.sort();
    all
}

fn pair(specifier: &str, target: &str) -> (String, String) {
    (specifier.to_string(), target.to_string())
}

#[test]
fn a_config_with_a_byte_order_mark_is_read() {
    let config = format!("\u{feff}{LIB_ALIAS}");
    let facts = extract(&[
        ("tsconfig.json", config.as_str()),
        ("src/app/a.ts", "import { x } from '@lib/x';\n"),
        ("src/lib/x.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(imports(&facts), [pair("@lib/x", "src/lib/x.ts")]);
}

#[test]
fn extends_without_the_json_suffix_is_followed() {
    let named = [
        ("tsconfig.base.json", "./tsconfig.base"),
        ("tsconfig.base.json", "./tsconfig.base.json"),
        ("base.json", "./base"),
    ];
    for (file, extends) in named {
        let config = format!(r#"{{ "extends": "{extends}" }}"#);
        let facts = extract(&[
            (file, LIB_ALIAS),
            ("tsconfig.json", config.as_str()),
            ("src/app/a.ts", "import { x } from '@lib/x';\n"),
            ("src/lib/x.ts", "export const x = 1;\n"),
        ]);
        assert_eq!(
            imports(&facts),
            [pair("@lib/x", "src/lib/x.ts")],
            "{extends}"
        );
    }
}

#[test]
fn an_alias_that_leaves_the_project_finds_no_file_inside() {
    let facts = extract(&[
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "paths": { "@shared/*": ["../shared/*"] } } }"#,
        ),
        ("src/a.ts", "import { s } from '@shared/s';\n"),
        ("shared/s.ts", "export const s = 1;\n"),
    ]);
    assert_eq!(imports(&facts), [pair("@shared/s", "unresolved")]);
}
