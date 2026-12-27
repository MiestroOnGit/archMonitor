//! Which declaration a Kotlin name stands for.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile,
};
use lang_kotlin::KotlinFrontend;

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    let sources: Vec<SourceFile> = files
        .iter()
        .map(|(path, contents)| SourceFile {
            path: path.into(),
            relative_path: path.into(),
            language: match path.rsplit('.').next() {
                Some("java") => LanguageId::java(),
                _ => LanguageId::kotlin(),
            },
            contents: contents.to_string(),
        })
        .collect();
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: Vec::new(),
        files: sources.clone(),
        with_tests: false,
    };
    let kotlin: Vec<_> = sources
        .into_iter()
        .filter(|file| file.language == LanguageId::kotlin())
        .collect();
    KotlinFrontend.extract(&cx, &kotlin).unwrap()
}

/// Pairs of implementor and contract.
fn implementations(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let facts = extract(files);
    let name = |id| {
        let ty = facts.types.iter().find(|ty| &ty.id == id).unwrap();
        ty.qualified_name.clone()
    };
    let found = facts.implementations.iter();
    found
        .map(|item| (name(&item.implementor), name(&item.contract)))
        .collect()
}

#[test]
fn an_explicit_import_wins_over_the_package() {
    let found = implementations(&[
        ("api/Cache.kt", "package shop.api\ninterface Cache\n"),
        ("infra/Cache.kt", "package shop.infra\nopen class Cache\n"),
        (
            "infra/Redis.kt",
            "package shop.infra\nimport shop.api.Cache\nclass Redis : Cache\n",
        ),
        (
            "infra/Local.kt",
            "package shop.infra\nimport shop.api.*\nclass Local : Cache()\n",
        ),
    ]);
    let pair = |from: &str, to: &str| (from.to_string(), to.to_string());
    assert_eq!(
        found,
        [
            pair("shop.infra.Redis", "shop.api.Cache"),
            pair("shop.infra.Local", "shop.infra.Cache"),
        ]
    );
}

#[test]
fn type_aliases_lead_to_their_target() {
    let found = implementations(&[
        ("api/Cache.kt", "package shop.api\ninterface Cache<T>\n"),
        (
            "infra/Names.kt",
            "package shop.infra\nimport shop.api.Cache\ntypealias Store = Cache<String>\ntypealias Alias = Store\ntypealias Loop = Loop\n",
        ),
        (
            "app/App.kt",
            "package shop.app\nimport shop.infra.*\nclass A : Alias\nclass B : Loop\n",
        ),
    ]);
    assert_eq!(found, [("shop.app.A".into(), "shop.api.Cache".into())]);
}

#[test]
fn functions_named_like_modifiers_do_not_hide_their_class() {
    let facts = extract(&[(
        "app/Door.kt",
        r#"package shop.app

class Door(a: A, b: B) {
    fun enter() {
        open()
        val wait = suspend { 1 }
    }

    fun leave(x: Any) = when (x) {
        is Key if x.fits -> close()
        else -> private()
    }
}
interface Clock { fun now(): Long }
"#,
    )]);
    assert!(facts.diagnostics.is_empty(), "{:?}", facts.diagnostics);
    let functions = facts.functions.iter();
    let names: Vec<_> = functions.map(|it| (it.name.as_str(), it.line)).collect();
    assert_eq!(names, [("enter", 4), ("leave", 9)]);
    assert_eq!(facts.injections[0].collaborator_count, 2);
}

#[test]
fn every_kind_of_body_is_scored() {
    let facts = extract(&[(
        "app/A.kt",
        r#"package app
class A(x: Int) {
    init { if (x > 1) { a() } }
    constructor(z: Long) : this(1) { if (z > 1) { b() } }
    val q: Int get() { if (a) { return 1 }; return 2 }
    var w = 1
        set(v) { if (v > 1) { field = v } }
    val l = { y: Int -> list.map { if (y > it) 1 else 2 } }
    fun f() = list.map { if (it) 1 else 2 }
}
"#,
    )]);
    let functions = facts.functions.iter();
    let found: Vec<_> = functions
        .map(|it| (it.name.as_str(), it.line, it.cyclomatic_complexity))
        .collect();
    assert_eq!(
        found,
        [
            ("init", 3, 2),
            ("constructor", 4, 2),
            ("get", 5, 2),
            ("set", 7, 2),
            ("l", 8, 2),
            ("f", 9, 2),
        ]
    );
}

#[test]
fn a_fun_interface_is_not_a_contract() {
    let facts = extract(&[(
        "app/A.kt",
        "package app\nfun interface Port {\n    fun go()\n}\ninterface Other\n",
    )]);
    let types = facts.types.iter();
    let found: Vec<_> = types
        .map(|ty| (ty.name.as_str(), ty.is_contract, ty.is_concrete))
        .collect();
    assert_eq!(found, [("Port", false, false), ("Other", true, false)]);
}
