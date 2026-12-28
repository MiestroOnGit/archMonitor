//! Every function is scored, also when its body is a single expression.

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, SourceFile};

/// Name, complexity, and nesting depth of each function.
fn scores(frontend: &dyn LanguageFrontend, source: &str) -> Vec<(String, u32, u32)> {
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
    let functions = frontend.extract(&cx, &[file]).unwrap().functions;
    let score = |it: archmonitor_plugin_api::FunctionFact| {
        (it.name, it.cyclomatic_complexity, it.nesting_depth)
    };
    functions.into_iter().map(score).collect()
}

#[test]
fn a_lambda_without_braces_is_scored() {
    let cases: [(&dyn LanguageFrontend, &str, u32); 7] = [
        (
            &lang_typescript::TypeScriptFrontend,
            "const f = (n: number) => n > 0 ? 1 : n < 0 ? 2 : 0;",
            3,
        ),
        (
            &lang_javascript::JavaScriptFrontend,
            "const f = (a, b) => a && b;",
            2,
        ),
        (
            &lang_java::JavaFrontend,
            "class A { F f = n -> n > 0 ? 1 : 0; }",
            2,
        ),
        (
            &lang_csharp::CSharpFrontend,
            "class A { F f = n => n switch { 1 => 1, 2 => 2, _ => 0 }; }",
            3,
        ),
        (
            &lang_python::PythonFrontend,
            "f = lambda n: 1 if n else 2\n",
            2,
        ),
        (
            &lang_rust::RustFrontend,
            "const F: G = |n| match n { 1 => 1, _ => 0 };",
            2,
        ),
        (
            &lang_rust::RustFrontend,
            "const F: G = |n| if n > 0 { if n > 1 {} };",
            3,
        ),
    ];
    for (frontend, source, complexity) in cases {
        assert_eq!(scores(frontend, source)[0].1, complexity, "{source}");
    }
    let nested = "const F: G = |n| if n > 0 { if n > 1 {} };";
    assert_eq!(scores(&lang_rust::RustFrontend, nested)[0].2, 2);
}

#[test]
fn a_function_that_returns_a_lambda_does_not_get_its_score() {
    let source = "const f = (a) => (b) => { if (a) { if (b) {} } };";
    let found = scores(&lang_typescript::TypeScriptFrontend, source);
    let complexity: Vec<u32> = found.iter().map(|it| it.1).collect();
    assert_eq!(complexity, [1, 3]);
}

#[test]
fn each_operator_of_a_rust_let_chain_counts() {
    let source = "fn f() { if let Some(v) = x && y && z {} }";
    assert_eq!(scores(&lang_rust::RustFrontend, source)[0].1, 4);
}

#[test]
fn csharp_members_other_than_methods_are_scored() {
    let source = "class A {
  public static A operator +(A a, A b) { if (a == b) { return a; } return b; }
  public static explicit operator int(A a) => a == null ? 0 : 1;
  ~A() { if (open) { } }
  int this[int i] { get { if (i > 0) { return 1; } return 0; } set { } }
  int Size => open ? 1 : 0;
  int Auto { get; set; }
  int Plain() => open ? 1 : 0;
}";
    let found = scores(&lang_csharp::CSharpFrontend, source);
    let found: Vec<(&str, u32)> = found.iter().map(|it| (it.0.as_str(), it.1)).collect();
    let expected = [
        ("operator +", 2),
        ("operator", 2),
        ("A", 2),
        ("get", 2),
        ("set", 1),
        ("get", 2),
        ("Plain", 2),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_match_in_the_selector_counts_its_own_branches_only() {
    let rust = "fn f() { match (match n { 1 => 1, 2 => 2, _ => 0 }) { 0 => 0, _ => 1 } }";
    assert_eq!(scores(&lang_rust::RustFrontend, rust)[0].1, 4);
    let csharp =
        "class A { int F() => (n switch { 1 => 1, 2 => 2, _ => 0 }) switch { 0 => 0, _ => 1 }; }";
    assert_eq!(scores(&lang_csharp::CSharpFrontend, csharp)[0].1, 4);
}

#[test]
fn a_function_value_is_named_after_what_holds_it() {
    let cases: [(&dyn LanguageFrontend, &str, &str); 14] = [
        (
            &lang_typescript::TypeScriptFrontend,
            "const pick = (n: number) => { return n; };",
            "pick",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "const pick = ((n) => n) as F;",
            "pick",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "class A { load = () => 1; }",
            "load",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "const { a, b } = () => 1;",
            "<anonymous>",
        ),
        (
            &lang_javascript::JavaScriptFrontend,
            "const o = { 'on-click': () => 1 };",
            "on-click",
        ),
        (
            &lang_javascript::JavaScriptFrontend,
            "module.exports.run = function () {};",
            "module.exports.run",
        ),
        (
            &lang_javascript::JavaScriptFrontend,
            "items.map((n) => n);",
            "<anonymous>",
        ),
        (&lang_python::PythonFrontend, "pick = lambda n: n\n", "pick"),
        (
            &lang_java::JavaFrontend,
            "class A { F pick = n -> n; }",
            "pick",
        ),
        (
            &lang_csharp::CSharpFrontend,
            "class A { F pick = n => n; }",
            "pick",
        ),
        (
            &lang_go::GoFrontend,
            "package a\nvar pick = func(n int) int { return n }",
            "pick",
        ),
        (
            &lang_kotlin::KotlinFrontend,
            "val pick: F = { n -> n }\n",
            "pick",
        ),
        (
            &lang_cpp::CppFrontend,
            "auto pick = [](int item) { return item; };",
            "pick",
        ),
        (&lang_rust::RustFrontend, "const PICK: F = |n| n;", "PICK"),
    ];
    for (frontend, source, name) in cases {
        assert_eq!(scores(frontend, source)[0].0, name, "{source}");
    }
    let nested = "void run() { each([](int item) { use(item); }); }";
    assert_eq!(scores(&lang_cpp::CppFrontend, nested)[1].0, "<anonymous>");
}
