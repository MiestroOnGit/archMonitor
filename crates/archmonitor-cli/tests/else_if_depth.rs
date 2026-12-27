//! An `else if` is a branch of the `if` before it, not a level inside it.

use archmonitor_plugin_api::{ExtractContext, FunctionFact, LanguageFrontend, SourceFile};

fn score(frontend: &dyn LanguageFrontend, source: &str) -> FunctionFact {
    let file = SourceFile {
        path: "/project/a".into(),
        relative_path: "a".into(),
        language: frontend.id(),
        contents: source.into(),
    };
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: Vec::new(),
        files: vec![file.clone()],
        with_tests: false,
    };
    let facts = frontend.extract(&cx, &[file]).unwrap();
    facts.functions[0].clone()
}

/// The languages with braces, each with a function around the body.
fn in_every_brace_language(body: &str) -> Vec<(Box<dyn LanguageFrontend>, String)> {
    vec![
        (
            Box::new(lang_java::JavaFrontend),
            format!("class A {{ void f() {{ {body} }} }}"),
        ),
        (
            Box::new(lang_csharp::CSharpFrontend),
            format!("class A {{ void F() {{ {body} }} }}"),
        ),
        (
            Box::new(lang_typescript::TypeScriptFrontend),
            format!("function f() {{ {body} }}"),
        ),
        (
            Box::new(lang_javascript::JavaScriptFrontend),
            format!("function f() {{ {body} }}"),
        ),
        (
            Box::new(lang_c::CFrontend),
            format!("void f() {{ {body} }}"),
        ),
        (
            Box::new(lang_cpp::CppFrontend),
            format!("void f() {{ {body} }}"),
        ),
        (
            Box::new(lang_go::GoFrontend),
            format!("package a\nfunc f() {{ {body} }}"),
        ),
        (
            Box::new(lang_rust::RustFrontend),
            format!("fn f() {{ {body} }}"),
        ),
        (
            Box::new(lang_kotlin::KotlinFrontend),
            format!("fun f() {{ {body} }}"),
        ),
    ]
}

#[track_caller]
fn assert_brace_languages(body: &str, depth: u32, complexity: u32) {
    for (frontend, source) in in_every_brace_language(body) {
        assert_scores(frontend.as_ref(), &source, depth, complexity);
    }
}

#[track_caller]
fn assert_scores(frontend: &dyn LanguageFrontend, source: &str, depth: u32, complexity: u32) {
    let function = score(frontend, source);
    assert_eq!(
        (function.nesting_depth, function.cyclomatic_complexity),
        (depth, complexity),
        "{}: {source}",
        frontend.id()
    );
}

#[test]
fn a_flat_chain_is_one_level() {
    assert_brace_languages(
        "if (a) { x(); } else if (b) { x(); } else if (c) { x(); } else if (d) { x(); } else if (e) { x(); } else { x(); }",
        1,
        6,
    );
    assert_scores(
        &lang_python::PythonFrontend,
        "def f():\n    if a:\n        x()\n    elif b:\n        x()\n    elif c:\n        x()\n    elif d:\n        x()\n    elif e:\n        x()\n    else:\n        x()\n",
        1,
        6,
    );
}

#[test]
fn an_if_inside_an_else_block_is_a_level() {
    assert_brace_languages("if (a) { x(); } else { if (b) { x(); } }", 2, 3);
    assert_brace_languages(
        "if (a) { x(); } else if (b) { x(); } else { if (c) { x(); } else if (d) { x(); } }",
        2,
        5,
    );
    assert_scores(
        &lang_python::PythonFrontend,
        "def f():\n    if a:\n        x()\n    elif b:\n        x()\n    else:\n        if c:\n            x()\n        elif d:\n            x()\n",
        2,
        5,
    );
}

#[test]
fn a_branch_of_a_chain_nests_from_the_depth_of_the_chain() {
    assert_brace_languages(
        "if (a) { x(); } else if (b) { x(); } else if (c) { if (d) { x(); } }",
        2,
        5,
    );
    assert_brace_languages(
        "if (a) { if (b) { x(); } else if (c) { x(); } else if (d) { x(); } }",
        2,
        5,
    );
}

#[test]
fn a_comment_does_not_hide_the_chain() {
    assert_brace_languages(
        "if (a) { x(); } else /* why */ if (b) { x(); } else // why\n if (c) { x(); }",
        1,
        4,
    );
}

#[test]
fn other_statements_without_braces_are_levels() {
    // Go and Rust require the braces. The Kotlin grammar cannot read `else while`.
    let cases = [
        ("if (a) if (b) x(); else x();", ["go", "rust", ""]),
        ("if (a) x(); else while (b) x();", ["go", "rust", "kotlin"]),
    ];
    for (body, unsupported) in cases {
        for (frontend, source) in in_every_brace_language(body) {
            if !unsupported.contains(&frontend.id().as_str()) {
                assert_scores(frontend.as_ref(), &source, 2, 3);
            }
        }
    }
}

#[test]
fn an_if_after_else_in_a_kotlin_when_is_a_level() {
    assert_scores(
        &lang_kotlin::KotlinFrontend,
        "fun f() { when (n) { 1 -> x()\n else -> if (b) { x(); } } }",
        2,
        3,
    );
}
