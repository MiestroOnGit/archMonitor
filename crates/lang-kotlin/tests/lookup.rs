//! Which declaration a Kotlin name stands for.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, Site, SourceFile, SourceLinks,
};
use lang_kotlin::KotlinFrontend;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    extract_with(files, None)
}

fn extract_with(files: &[(&str, &str)], links: Option<&dyn SourceLinks>) -> LanguageFacts {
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
    match links {
        Some(links) => KotlinFrontend.extract_with_links(&cx, &kotlin, links),
        None => KotlinFrontend.extract(&cx, &kotlin),
    }
    .unwrap()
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

#[derive(Default)]
struct Links {
    definitions: HashMap<Site, Site>,
    parents: HashMap<Site, Vec<Site>>,
}

impl SourceLinks for Links {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.definitions.get(site).cloned()
    }

    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        None
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.parents.get(site).cloned().unwrap_or_default()
    }
}

fn at((path, contents): (&str, &str), name: &str, occurrence: usize) -> Site {
    let (start, _) = contents.match_indices(name).nth(occurrence).unwrap();
    Site::new(Path::new(path), start..start + name.len())
}

#[test]
fn imported_type_and_aliased_parent_can_select_a_copy() {
    let port = "package port\ninterface Payment<T> { fun run() }\n";
    let files = [
        ("one/Payment.kt", port),
        ("two/Payment.kt", port),
        ("orders/App.kt", "package orders\n/* 🪙 */ import port.Payment as Payable\nimport port.*\nclass App : Payable<String> { override fun run() {} }\n"),
    ];
    let app = files[2];
    let mut links = Links::default();
    let plain = extract(&files);
    assert_eq!(plain, extract_with(&files, Some(&links)));
    assert_eq!(plain.implementations[0].contract, plain.types[1].id);
    let target = at(files[0], "Payment", 0);
    links
        .definitions
        .insert(at(app, "Payment", 0), target.clone());
    links
        .definitions
        .insert(at(app, "Payable", 1), target.clone());
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.edges.len(), 2);
    assert_eq!(
        facts.edges[0].to_file.as_deref(),
        Some(Path::new(files[0].0))
    );
    assert_eq!(facts.edges[0].raw_target, "port.Payment");
    assert_eq!(facts.edges[0].line, 2);
    assert_eq!(facts.edges[1].to_file, None);
    assert_eq!(facts.implementations.len(), 1);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);

    links.definitions.remove(&at(app, "Payable", 1));
    let targets = vec![
        at(files[1], "run", 0),
        at(app, "App", 0),
        target.clone(),
        target,
    ];
    links.parents.insert(at(app, "App", 0), targets);
    assert_eq!(extract_with(&files, Some(&links)), facts);
}

#[test]
fn alias_in_a_wrapper_and_each_injected_property_use_original_byte_ranges() {
    let files = [
        (
            "values/Order.kt",
            "package values\ndata class Order(val id: String)\n",
        ),
        ("svc/Order.kt", "package svc\nclass Order\n"),
        (
            "app/App.kt",
            r#"package app
import values.Order as Data
import svc.Order
// Größen 🪙
class App(
    val items: List<Data> = emptyList(), val a: Order, val b: Order
) {
    @Inject lateinit var data: Data
    @Inject fun connect(data: Data, svc: Order) {}
    fun test() = open()
}
"#,
        ),
    ];
    let app = files[2];
    let mut links = Links::default();
    let plain = extract(&files);
    assert_eq!(plain, extract_with(&files, Some(&links)));
    assert_eq!(plain.injections[0].collaborator_count, 3);
    for occurrence in 1..=3 {
        links
            .definitions
            .insert(at(app, "Data", occurrence), at(files[0], "Order", 0));
    }
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.injections.len(), 2);
    assert_eq!(facts.injections[0].collaborators, ["Order", "Order"]);
    assert_eq!(facts.injections[0].collaborator_count, 2);
    assert_eq!(facts.injections[1].collaborators, ["Order"]);
}

#[test]
fn explicit_import_cannot_be_redirected_to_another_package() {
    let files = [
        ("api/Cache.kt", "package api\ninterface Cache\n"),
        ("lib/Cache.kt", "package lib\ninterface Cache\n"),
        (
            "app/App.kt",
            "package app\nimport api.Cache\nclass App : Cache\n",
        ),
    ];
    let mut links = Links::default();
    for occurrence in 0..2 {
        links
            .definitions
            .insert(at(files[2], "Cache", occurrence), at(files[1], "Cache", 0));
    }
    links
        .parents
        .insert(at(files[2], "App", 0), vec![at(files[1], "Cache", 0)]);
    assert_eq!(extract_with(&files, Some(&links)), extract(&files));
}

#[test]
fn object_imports_use_the_owner_and_top_level_members_keep_their_own_file() {
    let api = "package shop.api\nobject Tools { fun start() {} }\nfun invoke() {}\n";
    let files = [
        ("one/Services.kt",api),
        ("two/Services.kt",api),
        ("app/App.kt","package app\nimport shop.api.Tools.start as run\nimport shop.api.invoke\nimport shop.api.*\nfun use() = shop.api.invoke()\n"),
    ];
    let mut links = Links::default();
    let app = files[2];
    links
        .definitions
        .insert(at(app, "Tools", 0), at(files[0], "Tools", 0));
    links
        .definitions
        .insert(at(app, "start", 0), at(files[1], "start", 0));
    for ordinal in 0..2 {
        links
            .definitions
            .insert(at(app, "invoke", ordinal), at(files[0], "invoke", 0));
    }
    let facts = extract_with(&files, Some(&links));
    let targets: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| edge.to_file.as_deref())
        .collect();
    let file = Some(Path::new(files[0].0));
    assert_eq!(targets, [file, file, None, file]);
}

#[test]
fn transparent_aliases_select_one_copy_for_data_and_contracts() {
    let files = [
        ("one/A.kt","package api\ninterface Port\ndata class Value(val x: Int)\nclass Duration\n"),
        ("two/B.kt","package api\ninterface Port\nclass Value\n"),
        ("app/App.kt","package app\ntypealias Config = api.Value\ntypealias Settings = Config\ntypealias Client = api.Port\nclass App(a: List<Settings>, b: Duration) : Client\n"),
    ];
    let app = files[2];
    let mut links = Links::default();
    for name in ["Value", "Port", "Duration"] {
        links
            .definitions
            .insert(at(app, name, 0), at(files[0], name, 0));
    }
    for alias in ["Config", "Settings", "Client"] {
        links
            .definitions
            .insert(at(app, alias, 1), at(app, alias, 0));
    }
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.injections[0].collaborators, ["Duration"]);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    links
        .definitions
        .insert(at(app, "Config", 1), at(app, "Settings", 0));
    let facts = extract_with(&files, Some(&links));
    assert_eq!(
        facts.injections[0].collaborators,
        ["List<Settings>", "Duration"]
    );
}

#[test]
fn an_expanded_type_alias_import_points_at_the_file_declaring_the_alias() {
    let files = [
        (
            "api/Models.kt",
            "package api\ndata class Plan(val id: Int)\n",
        ),
        (
            "facade/Store.kt",
            "package facade\ntypealias Goods = api.Plan\n",
        ),
        (
            "app/App.kt",
            "package app\nimport facade.Goods\nclass App(x: Goods)\n",
        ),
    ];
    let mut links = Links::default();
    let plan = at(files[0], "Plan", 0);
    links
        .definitions
        .insert(at(files[2], "Goods", 0), plan.clone());
    let edge = |links: &Links| {
        extract_with(&files, Some(links))
            .edges
            .into_iter()
            .find(|edge| edge.raw_target == "facade.Goods")
            .unwrap()
            .to_file
    };
    assert_eq!(edge(&links), None);
    links.definitions.insert(at(files[1], "Plan", 0), plan);
    assert_eq!(edge(&links), Some(files[1].0.into()));
}
