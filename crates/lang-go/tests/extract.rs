use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, TypeFact,
};
use lang_go::GoFrontend;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

const MODULE: &str = "module example.com/shop // the shop\n\ngo 1.21\n";

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    extract_below("", files)
}

/// Extract with `root` below the directory that holds the files.
fn extract_below(root: &str, files: &[(&str, &str)]) -> LanguageFacts {
    let dir = TempDir::new().unwrap();
    let project_root = dir.path().join(root);
    let mut sources = Vec::new();
    for (path, contents) in files {
        let absolute = dir.path().join(path);
        fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        fs::write(&absolute, contents).unwrap();
        if path.ends_with(".go") {
            sources.push(SourceFile {
                relative_path: PathBuf::from(absolute.strip_prefix(&project_root).unwrap()),
                path: absolute,
                language: LanguageId::go(),
                contents: contents.to_string(),
            });
        }
    }
    let cx = ExtractContext {
        project_root,
        roots: Vec::new(),
        files: sources.clone(),
        with_tests: false,
    };
    GoFrontend.extract(&cx, &sources).unwrap()
}

fn edges(facts: &LanguageFacts) -> Vec<(String, String)> {
    let id = |id: &archmonitor_plugin_api::PackageId| id.as_str().replace("go:", "");
    facts
        .edges
        .iter()
        .map(|edge| (id(&edge.from_package), id(&edge.to_package)))
        .collect()
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.to_string(), to.to_string())
}

fn implementors(facts: &LanguageFacts, contract: &str) -> Vec<String> {
    let named = |id| {
        facts
            .types
            .iter()
            .find(|ty: &&TypeFact| &ty.id == id)
            .unwrap()
    };
    let mut names: Vec<String> = facts
        .implementations
        .iter()
        .filter(|item| named(&item.contract).qualified_name == contract)
        .map(|item| named(&item.implementor).qualified_name.clone())
        .collect();
    names.sort();
    names
}

fn is_contract(facts: &LanguageFacts, name: &str) -> bool {
    facts
        .types
        .iter()
        .any(|ty| ty.name == name && ty.is_contract)
}

#[test]
fn imports_resolve_through_go_mod() {
    let facts = extract(&[
        ("go.mod", MODULE),
        ("shop.go", "package shop\n"),
        ("store/db.go", "package store\n"),
        (
            "api/api.go",
            "package api\n\nimport (\n\t\"C\"\n\t\"fmt\"\n\tdb \"example.com/shop/store\"\n\t\"example.com/shop\"\n\t\"example.com/shop/gone\"\n\t\"example.com/shopping/x\"\n)\n",
        ),
    ]);
    assert_eq!(edges(&facts), [pair("api", "store"), pair("api", ".")]);
    let unresolved: Vec<_> = facts
        .unresolved
        .iter()
        .map(|item| (item.line, item.target.as_str(), item.external))
        .collect();
    assert_eq!(
        unresolved,
        [
            (5, "fmt", true),
            (8, "example.com/shop/gone", false),
            (9, "example.com/shopping/x", true),
        ]
    );
}

#[test]
fn nested_modules_and_enclosing_modules_resolve() {
    let nested = extract(&[
        ("go.mod", MODULE),
        ("tools/go.mod", "module example.com/tools\n"),
        ("tools/gen/gen.go", "package gen\n"),
        (
            "cmd/main.go",
            "package main\n\nimport \"example.com/tools/gen\"\n",
        ),
    ]);
    assert_eq!(edges(&nested), [pair("cmd", "tools/gen")]);

    let below = extract_below(
        "svc",
        &[
            ("go.mod", MODULE),
            ("svc/store/db.go", "package store\n"),
            (
                "svc/api/api.go",
                "package api\n\nimport \"example.com/shop/svc/store\"\n",
            ),
        ],
    );
    assert_eq!(edges(&below), [pair("api", "store")]);
}

#[test]
fn external_test_packages_do_not_form_cycles() {
    let facts = extract(&[
        ("go.mod", MODULE),
        ("store/db.go", "package store\n"),
        (
            "store/db_test.go",
            "package store_test\n\nimport \"example.com/shop/api\"\n",
        ),
        (
            "api/api.go",
            "package api\n\nimport \"example.com/shop/store\"\n",
        ),
    ]);
    assert_eq!(
        edges(&facts),
        [pair("store_test", "api"), pair("api", "store")]
    );
}

#[test]
fn types_implement_interfaces_by_method_set() {
    let facts = extract(&[
        ("go.mod", MODULE),
        (
            "port/port.go",
            "package port\n\ntype Reader interface {\n\tGet(id string, n int) (string, error)\n}\n\ntype Store interface {\n\tReader\n\tPut(a, b string)\n}\n\ntype Sealed interface{ seal() }\n",
        ),
        (
            "mem/base.go",
            "package mem\n\ntype Base struct{}\n\nfunc (b *Base) Get(id string, n int) (s string, err error) { return }\n",
        ),
        (
            "mem/store.go",
            "package mem\n\ntype Store struct {\n\t*Base\n}\n\nfunc (s Store) Put(a string, b string) {}\n\ntype Wrong struct{}\n\nfunc (Wrong) Get(id string) string { return id }\n\nfunc (Wrong) seal() {}\n",
        ),
        (
            "wrap/wrap.go",
            "package wrap\n\nimport m \"example.com/shop/mem\"\n\ntype Wrapped[T any] struct{ m.Store }\n",
        ),
    ]);
    assert_eq!(
        implementors(&facts, "port.Reader"),
        ["mem.Base", "mem.Store", "wrap.Wrapped"]
    );
    assert_eq!(
        implementors(&facts, "port.Store"),
        ["mem.Store", "wrap.Wrapped"]
    );
    assert!(implementors(&facts, "port.Sealed").is_empty());
}

#[test]
fn interfaces_without_known_methods_are_not_contracts() {
    let facts = extract(&[
        ("go.mod", MODULE),
        (
            "a/a.go",
            "package a\n\nimport \"io\"\n\ntype Empty interface{}\ntype Number interface{ ~int | ~float64 }\ntype Closer interface{ io.Closer }\ntype Port interface{ Run() }\ntype ID = string\n",
        ),
    ]);
    for name in ["Empty", "Number", "Closer"] {
        assert!(!is_contract(&facts, name), "{name}");
    }
    assert!(is_contract(&facts, "Port"));
    assert!(!facts.types.iter().any(|ty| ty.name == "ID"));
}

#[test]
fn constructors_count_collaborators() {
    let facts = extract(&[(
        "a/a.go",
        "package a\n\ntype Service struct{}\n\nfunc NewService(ctx context.Context, a, b *Repo, c clock.Clock, name string, opts ...Option) (*Service, error) {\n\treturn nil, nil\n}\n\nfunc Newest(a *Repo) *Service { return nil }\n",
    )]);
    assert_eq!(facts.injections.len(), 1);
    assert_eq!(
        facts.injections[0].collaborators,
        ["Repo", "Repo", "clock.Clock"]
    );
}

#[test]
fn functions_and_local_types_are_scored() {
    let facts = extract(&[(
        "a/a.go",
        "package a\n\nfunc (s *S) Run(n int) int {\n\ttype local struct{}\n\tfor {\n\t\tswitch n {\n\t\tcase 1:\n\t\tcase 2:\n\t\tdefault:\n\t\t}\n\t}\n}\n",
    )]);
    let run = &facts.functions[0];
    assert_eq!((run.name.as_str(), run.nesting_depth), ("Run", 2));
    assert_eq!(run.cyclomatic_complexity, 4);
    assert!(facts.types[0].nested_in_function);
}

fn implementations(facts: &LanguageFacts) -> Vec<(&str, &str)> {
    let name = |id| {
        let ty = facts.types.iter().find(|ty| &ty.id == id).unwrap();
        ty.qualified_name.as_str()
    };
    let mut found: Vec<_> = facts
        .implementations
        .iter()
        .map(|item| (name(&item.implementor), name(&item.contract)))
        .collect();
    found.sort();
    found
}

#[test]
fn unexported_methods_belong_to_the_package_that_declares_them() {
    let facts = extract(&[
        ("go.mod", MODULE),
        (
            "ast/ast.go",
            "package ast\ntype Node interface { Pos() int; node() }\ntype Ident struct{}\nfunc (*Ident) Pos() int { return 1 }\nfunc (*Ident) node() {}\nfunc (*Ident) Mark() {}\n",
        ),
        (
            "ext/ext.go",
            "package ext\nimport \"example.com/shop/ast\"\ntype Marked interface { ast.Node; Mark() }\ntype Other struct{}\nfunc (Other) Pos() int { return 1 }\nfunc (Other) node() {}\nfunc (Other) Mark() {}\n",
        ),
    ]);
    assert_eq!(
        implementations(&facts),
        [("ast.Ident", "ast.Node"), ("ast.Ident", "ext.Marked")]
    );
}

#[test]
fn assertions_name_implementations_that_methods_do_not_show() {
    let facts = extract(&[
        ("go.mod", MODULE),
        (
            "app/app.go",
            r#"package app

import (
	"database/sql"
	"net/http"
)

type HTTPClient interface { Do(req *http.Request) (*http.Response, error) }
type Querier interface { Query(q string) error }
type Closer interface { Close() error }
type DB struct{ *sql.DB }

var _ HTTPClient = (*http.Client)(nil)
var (
	_ Querier = &DB{}
	_ Querier = (*sql.DB)(nil)
)
"#,
        ),
    ]);
    assert!(
        !is_contract(&facts, "HTTPClient"),
        "only a library type has it"
    );
    assert!(is_contract(&facts, "Closer"));
    // Nothing else implements `Closer`, and `DB` may get `Close` from `*sql.DB`.
    assert_eq!(
        implementations(&facts),
        [("app.DB", "app.Closer"), ("app.DB", "app.Querier")]
    );
}

#[test]
fn a_generator_beside_a_package_is_not_part_of_it() {
    let facts = extract(&[
        ("go.mod", MODULE),
        (
            "store/doc_gen.go",
            "//go:build ignore\n\npackage main\nimport \"example.com/shop/app\"\nfunc main() {}\n",
        ),
        (
            "store/store.go",
            "package store\ntype Base struct{}\nfunc (Base) Ping() error { return nil }\n",
        ),
        (
            "app/app.go",
            "package app\nimport \"example.com/shop/store\"\ntype Pinger interface { Ping() error; Name() string }\ntype Svc struct{ store.Base }\nfunc (Svc) Name() string { return \"\" }\n",
        ),
    ]);
    assert_eq!(implementations(&facts), [("app.Svc", "app.Pinger")]);
    assert_eq!(
        edges(&facts),
        [pair("store_main", "app"), pair("app", "store")]
    );
}

#[test]
fn syntax_that_is_newer_than_the_grammar_is_read() {
    let facts = extract(&[(
        "a.go",
        "package a\n\ntype R struct{}\n\nfunc (r R) Map[T any](f func(T) T, v T) T {\n\treturn f(v)\n}\n\nfunc F() {\n\ts, n := new(\"hello\"), new(6 * 7)\n\tuse(s, n)\n}\n",
    )]);
    assert!(facts.diagnostics.is_empty(), "{:?}", facts.diagnostics);
    let functions = facts.functions.iter();
    let found: Vec<_> = functions.map(|it| (it.name.as_str(), it.line)).collect();
    assert_eq!(found, [("Map", 5), ("F", 9)]);
}
