use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, TypeFact, TypeKind,
};
use lang_kotlin::KotlinFrontend;
use std::path::PathBuf;

fn source(path: &str, contents: &str) -> SourceFile {
    let language = if path.ends_with(".java") {
        LanguageId::java()
    } else {
        LanguageId::kotlin()
    };
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language,
        contents: contents.to_string(),
    }
}

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    let all: Vec<SourceFile> = files
        .iter()
        .map(|(path, text)| source(path, text))
        .collect();
    let kotlin: Vec<SourceFile> = all
        .iter()
        .filter(|file| file.language == LanguageId::kotlin())
        .cloned()
        .collect();
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: Vec::new(),
        files: all,
        with_tests: false,
    };
    KotlinFrontend.extract(&cx, &kotlin).unwrap()
}

fn ty<'a>(facts: &'a LanguageFacts, qualified: &str) -> &'a TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.qualified_name == qualified)
        .unwrap_or_else(|| panic!("missing {qualified} in {:?}", facts.types))
}

fn edges(facts: &LanguageFacts) -> Vec<(u32, &str, Option<&str>)> {
    facts
        .edges
        .iter()
        .map(|edge| {
            let file = edge.to_file.as_deref().and_then(|file| file.to_str());
            (edge.line, edge.to_package.as_str(), file)
        })
        .collect()
}

const STORE: (&str, &str) = (
    "src/shop/store/Table.kt",
    "package shop.store\n\nclass Table { class Row }\n\nfun open() = Table()\n",
);

#[test]
fn imports_and_qualified_names_become_edges() {
    let facts = extract(&[
        STORE,
        (
            "src/shop/api/Api.kt",
            "package shop.api\n\nimport shop.store.Table\nimport shop.store.Table.Row as R\nimport shop.store.open\nimport shop.store.*\nimport shop.gone.X\nimport org.other.Y\n\nfun f(t: shop.store.Table) = shop.store.Table.Row()\n",
        ),
    ]);
    let table = Some("src/shop/store/Table.kt");
    assert_eq!(
        edges(&facts),
        [
            (3, "kotlin:shop.store", table),
            (4, "kotlin:shop.store", table),
            (5, "kotlin:shop.store", None),
            (6, "kotlin:shop.store", None),
            (10, "kotlin:shop.store", table),
            (10, "kotlin:shop.store", table),
        ]
    );
    let unresolved: Vec<_> = facts
        .unresolved
        .iter()
        .map(|item| (item.target.as_str(), item.external))
        .collect();
    assert_eq!(unresolved, [("shop.gone.X", true), ("org.other.Y", true)]);
}

#[test]
fn java_files_of_the_project_resolve() {
    let facts = extract(&[
        (
            "src/shop/db/Db.java",
            "// Copyright\npackage shop.db;\n\npublic class Db {}\n",
        ),
        ("src/shop/api/Util.java", "package shop.api;\nclass Util {}\n"),
        (
            "src/shop/api/Api.kt",
            "package shop.api\n\nimport shop.db.Db\nimport shop.api.Util\nimport org.other.Y\n\nclass Api\n",
        ),
    ]);
    assert_eq!(
        edges(&facts),
        [(3, "java:shop.db", Some("src/shop/db/Db.java"))]
    );
    assert_eq!(facts.unresolved.len(), 1);
}

#[test]
fn supertypes_resolve_like_kotlin_scopes() {
    let facts = extract(&[
        (
            "src/shop/port/Ports.kt",
            "package shop.port\n\ninterface Port\nabstract class Base(n: Int) : Port\nsealed class State {\n    object On : State()\n}\n",
        ),
        (
            "src/shop/app/App.kt",
            "package shop.app\n\nimport shop.port.*\nimport shop.port.Port as P\n\nclass A : Base(1)\nclass B(p: P) : P by p\nclass C : shop.port.Port\nclass D : Missing\nval e = object : Port {\n}\n",
        ),
    ]);
    let name = |id| facts.types.iter().find(|ty| &ty.id == id).unwrap();
    let mut found: Vec<_> = facts
        .implementations
        .iter()
        .map(|item| {
            (
                name(&item.implementor).name.as_str(),
                name(&item.contract).name.as_str(),
            )
        })
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            ("$anon10", "Port"),
            ("A", "Base"),
            ("B", "Port"),
            ("Base", "Port"),
            ("C", "Port"),
            ("On", "State"),
        ]
    );
    assert!(ty(&facts, "shop.port.State").is_contract);
}

#[test]
fn nesting_follows_inner_and_companion() {
    let facts = extract(&[(
        "src/a/A.kt",
        "package a\n\nclass A {\n    class Static\n    inner class Inner\n    enum class Kind { X }\n    companion object {\n        class Deep\n    }\n    fun f() {\n        class Local\n    }\n}\n",
    )]);
    let flags = |name: &str| {
        let ty = ty(&facts, name);
        (ty.is_nested, ty.is_static_nested, ty.nested_in_function)
    };
    assert_eq!(flags("a.A"), (false, false, false));
    assert_eq!(flags("a.A.Static"), (true, true, false));
    assert_eq!(flags("a.A.Inner"), (true, false, false));
    assert_eq!(flags("a.A.Deep"), (true, true, false));
    assert_eq!(flags("a.A.Local"), (true, false, true));
    assert_eq!(ty(&facts, "a.A.Kind").kind, TypeKind::Enum);
    assert_eq!(facts.types.len(), 6);
}

#[test]
fn constructors_count_collaborators_but_value_classes_do_not() {
    let facts = extract(&[(
        "src/a/A.kt",
        "package a\n\nclass Service @Inject constructor(private val repo: Repo, clock: Clock?, name: String, retries: Int = 3) {\n    @Inject\n    lateinit var log: Log\n    lateinit var plain: Log\n}\n\ndata class Order(val a: Line, val b: Line)\n",
    )]);
    let found: Vec<_> = facts
        .injections
        .iter()
        .map(|item| item.collaborators.join(","))
        .collect();
    assert_eq!(found, ["Repo,Clock?", "Log"]);
}

#[test]
fn functions_count_lambda_bodies() {
    let facts = extract(&[(
        "src/a/A.kt",
        "package a\n\nfun run(items: List<Int>): Int {\n    items.forEach {\n        if (it > 1 && it < 9) {\n            println(it)\n        }\n    }\n    return when (items.size) {\n        0 -> 1\n        1 -> 2\n        else -> 3\n    }\n}\n",
    )]);
    let run = &facts.functions[0];
    assert_eq!((run.name.as_str(), run.line_count), ("run", 12));
    assert_eq!((run.nesting_depth, run.cyclomatic_complexity), (1, 5));
}

#[test]
fn package_paths_follow_files_that_skip_the_common_prefix() {
    let facts = extract(&[(
        "src/store/Table.kt",
        "package com.shop.store\n\nclass Table\n",
    )]);
    let path = |name: &str| {
        let package = facts.packages.iter().find(|item| item.name == name);
        package.unwrap().path.clone()
    };
    assert_eq!(path("com.shop.store"), PathBuf::from("src/store"));
    assert_eq!(path("com.shop"), PathBuf::from("src"));
}

#[test]
fn comments_and_line_counts_are_read_behind_rewritten_code() {
    let rest = "\n// archmonitor:ignore no_nested_types -- a reason\ninterface Unused {\n    fun x() // beside\n}\n/* two\n   lines */\n// last\n";
    for code in [
        "class A {\n    fun go() { open() }\n    fun open() {}\n}\n",
        "class A {\n    fun f(x: Any) = when (x) {\n        is Int if x > 3 -> 1\n        else -> 2\n    }\n}\n",
        "class A {\n    val f = suspend { 1 }\n}\n",
        "class A {\n    interface Lock { fun turn() }\n}\ninterface Key { fun turn() }\n",
    ] {
        let file = source("src/a/A.kt", &format!("package a\n\n{code}{rest}"));
        let first = 4 + code.lines().count() as u32;
        let comments = KotlinFrontend.comments(&file).unwrap();
        let found: Vec<_> = comments
            .iter()
            .map(|comment| (comment.line, comment.text.as_str(), comment.beside_code))
            .collect();
        let expected = [
            (
                first,
                "// archmonitor:ignore no_nested_types -- a reason",
                false,
            ),
            (first + 2, "// beside", true),
            (first + 4, "/* two\n   lines */", false),
            (first + 6, "// last", false),
        ];
        assert_eq!(found, expected, "{code}");
        let metrics = KotlinFrontend.file_metrics(&file);
        assert_eq!(metrics.line_count, first + 6, "{code}");
        assert_eq!(metrics.code_line_count, first + 2, "{code}");
    }
}
