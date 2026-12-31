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
    extract_below("", files)
}

/// Like [`extract`], for a project in the directory `project` of the files.
fn extract_below(project: &str, files: &[(&str, &str)]) -> LanguageFacts {
    let directory = std::env::temp_dir().join(format!(
        "archmonitor-tsconfig-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let root = directory.join(project);
    let mut sources = Vec::new();
    for (relative, contents) in files {
        let path = directory.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        let in_project = path.strip_prefix(&root).map(PathBuf::from);
        if let (true, Ok(relative_path)) = (relative.ends_with(".ts"), in_project) {
            sources.push(SourceFile {
                path,
                relative_path,
                language: LanguageId::typescript(),
                contents: contents.to_string(),
            });
        }
    }
    let cx = ExtractContext {
        project_root: root,
        roots: Vec::new(),
        files: sources.clone(),
        with_tests: false,
    };
    let facts = TypeScriptFrontend.extract(&cx, &sources).unwrap();
    let _ = fs::remove_dir_all(&directory);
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

const PACKAGE_ALIASES: &str = r#"{ "compilerOptions": { "paths": {
    "@app/*": ["./packages/app/src/*"],
    "@lib/*": ["./packages/lib/src/*"]
} } }"#;

const PACKAGES: [(&str, &str); 5] = [
    ("tsconfig.base.json", PACKAGE_ALIASES),
    (
        "packages/app/tsconfig.json",
        r#"{ "extends": "../../tsconfig.base.json" }"#,
    ),
    (
        "packages/app/src/a.ts",
        "import { x } from '@lib/x';\nimport { b } from '@app/b';\n",
    ),
    ("packages/app/src/b.ts", "export const b = 1;\n"),
    ("packages/lib/src/x.ts", "export const x = 1;\n"),
];

#[test]
fn inherited_paths_start_at_the_config_that_declares_them() {
    let facts = extract(&PACKAGES);
    let expected = [
        pair("@app/b", "packages/app/src/b.ts"),
        pair("@lib/x", "packages/lib/src/x.ts"),
    ];
    assert_eq!(imports(&facts), expected);
}

#[test]
fn inherited_paths_reach_a_project_below_their_config() {
    let facts = extract_below("packages/app", &PACKAGES);
    let expected = [pair("@app/b", "src/b.ts"), pair("@lib/x", "unresolved")];
    assert_eq!(imports(&facts), expected);
}

#[test]
fn a_sveltekit_app_in_a_subdirectory_finds_its_lib() {
    // SvelteKit writes the aliases to a config in a directory beside `src`.
    let facts = extract(&[
        (
            "apps/web/tsconfig.json",
            r#"{ "extends": "./.svelte-kit/tsconfig.json" }"#,
        ),
        (
            "apps/web/.svelte-kit/tsconfig.json",
            r#"{ "compilerOptions": { "paths": {
                "$lib": ["../src/lib"], "$lib/*": ["../src/lib/*"]
            } } }"#,
        ),
        (
            "apps/web/src/routes/+page.ts",
            "import { util } from '$lib/util';\nimport { all } from '$lib';\n",
        ),
        ("apps/web/src/lib/util.ts", "export const util = 1;\n"),
        ("apps/web/src/lib/index.ts", "export const all = 1;\n"),
    ]);
    let expected = [
        pair("$lib", "apps/web/src/lib/index.ts"),
        pair("$lib/util", "apps/web/src/lib/util.ts"),
    ];
    assert_eq!(imports(&facts), expected);
}

#[test]
fn a_base_url_of_the_child_moves_inherited_paths() {
    let facts = extract(&[
        ("tsconfig.base.json", LIB_ALIAS),
        (
            "web/tsconfig.json",
            r#"{ "extends": "../tsconfig.base.json", "compilerOptions": { "baseUrl": "." } }"#,
        ),
        ("web/src/a.ts", "import { x } from '@lib/x';\n"),
        ("web/src/lib/x.ts", "export const x = 1;\n"),
        ("src/lib/x.ts", "export const x = 2;\n"),
    ]);
    assert_eq!(imports(&facts), [pair("@lib/x", "web/src/lib/x.ts")]);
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

#[test]
fn aliases_of_a_referenced_config_resolve() {
    // What `npm create vite` writes: the root config only names two others.
    let facts = extract(&[
        (
            "tsconfig.json",
            r#"{ "files": [], "references": [
                { "path": "./tsconfig.node.json" }, { "path": "./tsconfig.app.json" }
            ] }"#,
        ),
        (
            "tsconfig.node.json",
            r#"{ "compilerOptions": {}, "include": ["vite.config.ts"] }"#,
        ),
        (
            "tsconfig.app.json",
            r#"{ "compilerOptions": { "baseUrl": ".", "paths": { "@lib/*": ["src/lib/*"] } },
                "include": ["src"] }"#,
        ),
        (
            "src/app/a.ts",
            "import { x } from '@lib/x';\nimport { y } from 'src/lib/y';\nimport { gone } from '@lib/gone';\nimport React from 'react';\n",
        ),
        ("src/lib/x.ts", "export const x = 1;\n"),
        ("src/lib/y.ts", "export const y = 1;\n"),
    ]);
    let expected = [
        pair("@lib/gone", "unresolved"),
        pair("@lib/x", "src/lib/x.ts"),
        pair("react", "external"),
        pair("src/lib/y", "src/lib/y.ts"),
    ];
    assert_eq!(imports(&facts), expected);
}

#[test]
fn a_reference_may_name_a_directory() {
    let facts = extract(&[
        (
            "tsconfig.json",
            r#"{ "references": [{ "path": "./config" }] }"#,
        ),
        (
            "config/tsconfig.json",
            r#"{ "extends": "./base", "include": ["../src"] }"#,
        ),
        (
            "config/base.json",
            r#"{ "compilerOptions": { "paths": { "@lib/*": ["../src/lib/*"] } } }"#,
        ),
        ("src/app/a.ts", "import { x } from '@lib/x';\n"),
        ("src/lib/x.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(imports(&facts), [pair("@lib/x", "src/lib/x.ts")]);
}

#[test]
fn the_nearest_referenced_config_comes_first() {
    let facts = extract(&[
        (
            "tsconfig.json",
            r#"{ "files": [], "references": [
                { "path": "./tsconfig.site.json" }, { "path": "./admin/tsconfig.admin.json" }
            ] }"#,
        ),
        (
            "tsconfig.site.json",
            r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"] } } }"#,
        ),
        (
            "admin/tsconfig.admin.json",
            r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"], "@admin/*": ["./src/*"] } } }"#,
        ),
        ("admin/src/a.ts", "import { x } from '@/x';\n"),
        ("admin/src/x.ts", "export const x = 1;\n"),
        (
            "src/b.ts",
            "import { x } from '@/x';\nimport { only } from '@/only';\nimport { o } from '@admin/only';\n",
        ),
        ("src/x.ts", "export const x = 2;\n"),
        ("admin/src/only.ts", "export const only = 1;\n"),
    ]);
    let expected = [
        // A config in another directory does not replace an alias of this one.
        pair("@/only", "unresolved"),
        pair("@/x", "admin/src/x.ts"),
        pair("@/x", "src/x.ts"),
        pair("@admin/only", "admin/src/only.ts"),
    ];
    assert_eq!(imports(&facts), expected);
}

#[test]
fn references_in_a_loop_are_read_once() {
    let facts = extract(&[
        (
            "tsconfig.json",
            r#"{ "references": [{ "path": "./tsconfig.app.json" }, { "path": "." }] }"#,
        ),
        (
            "tsconfig.app.json",
            r#"{ "compilerOptions": { "paths": { "@lib/*": ["src/lib/*"] } },
                "references": [{ "path": "./tsconfig.json" }, { "path": "./tsconfig.app.json" }] }"#,
        ),
        ("src/app/a.ts", "import { x } from '@lib/x';\n"),
        ("src/lib/x.ts", "export const x = 1;\n"),
    ]);
    assert_eq!(imports(&facts), [pair("@lib/x", "src/lib/x.ts")]);
}

#[test]
fn only_an_indexed_file_variant_can_displace_a_guessed_extension() {
    use archmonitor_plugin_api::{Site, SourceLinks};

    struct Module(&'static str);
    impl SourceLinks for Module {
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            Some(self.0.into())
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
    }
    let dir = std::env::temp_dir().join(format!("archmonitor-suffix-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("tsconfig.json"),r#"{"compilerOptions":{"moduleSuffixes":[".native.test",""],"paths":{"@c":["common/config.js"]}}}"#).unwrap();
    let src = |path: &str, text: &str| SourceFile {
        path: dir.join(path),
        relative_path: path.into(),
        language: LanguageId::typescript(),
        contents: text.into(),
    };
    let cx = ExtractContext {
        project_root: dir.clone(),
        roots: vec![],
        files: vec![
            src("orders.ts", "import './common/config.js'; import '@c';"),
            src("common/config.ts", ""),
            src("common/config.native.test.ts", ""),
            src("common/unrelated.ts", ""),
        ],
        with_tests: false,
    };
    let check = |target| {
        imports(
            &TypeScriptFrontend
                .extract_with_links(&cx, &cx.files, &Module(target))
                .unwrap(),
        )
    };
    let expected = |path| [pair("./common/config.js", path), pair("@c", path)];
    assert_eq!(
        check("common/config.native.test.ts"),
        expected("common/config.native.test.ts")
    );
    assert_eq!(check("common/unrelated.ts"), expected("common/config.ts"));
    assert_eq!(
        imports(&TypeScriptFrontend.extract(&cx, &cx.files).unwrap()),
        expected("common/config.ts")
    );
    let _ = fs::remove_dir_all(&dir);
}
