//! Which class or function each language puts around a function.

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, SourceFile};

/// Each function with a body as `scope/name`.
fn scopes(frontend: &dyn LanguageFrontend, name: &str, source: &str) -> Vec<String> {
    let file = SourceFile {
        path: format!("/project/src/{name}").into(),
        relative_path: format!("src/{name}").into(),
        language: frontend.id(),
        contents: source.into(),
    };
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["src".into()],
        files: vec![file.clone()],
        with_tests: false,
    };
    let facts = frontend.extract(&cx, &[file]).unwrap();
    let functions = facts.functions.into_iter();
    functions
        .map(|item| format!("{}/{}", item.scope.unwrap_or_default(), item.name))
        .collect()
}

#[test]
fn methods_name_their_class() {
    let java =
        "package a;\nclass Shop {\n  void run() {}\n  static class Cart { void run() {} }\n}\n";
    let expected = ["Shop/run", "Shop.Cart/run"];
    assert_eq!(
        scopes(&lang_java::JavaFrontend, "Shop.java", java),
        expected
    );
    let csharp = "namespace A {\n class Shop {\n  void run() {}\n }\n}\n";
    let found = scopes(&lang_csharp::CSharpFrontend, "Shop.cs", csharp);
    assert_eq!(found, ["A.Shop/run"]);
    let kotlin = "package a\nclass Shop {\n  fun run() { }\n  companion object { fun run() { } }\n}\nobject Cart { fun run() { } }\n";
    let found = scopes(&lang_kotlin::KotlinFrontend, "Shop.kt", kotlin);
    assert_eq!(found[0], "Shop/run");
    assert_eq!(found[2], "Cart/run");
    let python = "class Shop:\n    def run(self):\n        def run():\n            pass\ndef run():\n    pass\n";
    let found = scopes(&lang_python::PythonFrontend, "shop.py", python);
    assert_eq!(found, ["Shop/run", "Shop.run/run", "/run"]);
    let script = "class Shop {\n  run() {}\n}\nfunction load() {\n  each(() => 1);\n}\n";
    let expected = ["Shop/run", "/load", "load/<anonymous>"];
    let found = scopes(&lang_typescript::TypeScriptFrontend, "shop.ts", script);
    assert_eq!(found, expected);
    let found = scopes(&lang_javascript::JavaScriptFrontend, "shop.js", script);
    assert_eq!(found, expected);
}

#[test]
fn functions_outside_of_their_type_name_it_too() {
    let rust = "struct Shop;\nimpl Shop {\n    fn run(&self) {}\n}\nimpl Drop for Shop {\n    fn run(&self) {}\n}\nmod a {\n    fn run() {}\n}\n";
    let found = scopes(&lang_rust::RustFrontend, "lib.rs", rust);
    assert_eq!(found, ["Shop/run", "Shop(Drop)/run", "a/run"]);
    let go = "package a\n\nfunc (s *Shop) Run() {}\nfunc (c Cart) Run() {}\nfunc Run() {}\n";
    let found = scopes(&lang_go::GoFrontend, "shop.go", go);
    assert_eq!(found, ["Shop/Run", "Cart/Run", "/Run"]);
    let cpp = "class Shop {\n  void run() {}\n};\nvoid Shop::run() {}\nint *Cart::run() {}\nvoid run() {}\n";
    let found = scopes(&lang_cpp::CppFrontend, "shop.cpp", cpp);
    assert_eq!(found, ["Shop/run", "Shop/run", "Cart/run", "/run"]);
}

#[test]
fn a_function_names_all_that_its_declaration_says_about_its_place() {
    let cpp = "void ns::Shop::run() {}\nvoid ns::Cart::run() {}\nShop& Shop::self() {}\nCart&& Cart::self() {}\n";
    let found = scopes(&lang_cpp::CppFrontend, "shop.cpp", cpp);
    assert_eq!(
        found,
        ["ns.Shop/run", "ns.Cart/run", "Shop/self", "Cart/self"]
    );
    let kotlin = "package a\nfun Shop.toDto() { }\nfun Cart?.toDto() { }\nclass Item {\n  fun run() { }\n  companion object { fun run() { } }\n}\n";
    let found = scopes(&lang_kotlin::KotlinFrontend, "Shop.kt", kotlin);
    let expected = [
        "Shop/toDto",
        "Cart?/toDto",
        "Item/run",
        "Item.Companion/run",
    ];
    assert_eq!(found, expected);
    let csharp = "class Shop : IA, IB {\n void IA.Dispose() {}\n void IB.Dispose() {}\n}\n";
    let found = scopes(&lang_csharp::CSharpFrontend, "Shop.cs", csharp);
    assert_eq!(found, ["Shop.IA./Dispose", "Shop.IB./Dispose"]);
}

#[test]
fn unnamed_javascript_code_is_named_by_what_it_is_for() {
    let script = "const a = { load() {} };\nconst b = { load() {} };\nconst C = class { load() {} };\nit('adds', () => {});\nit('removes', () => {});\napp.get(`/users`, function () {});\nrun(() => {});\n";
    let expected = [
        "a/load",
        "b/load",
        "C/load",
        "it(adds)/<anonymous>",
        "it(removes)/<anonymous>",
        "app.get(/users)/<anonymous>",
        "/<anonymous>",
    ];
    for (frontend, name) in [
        (
            &lang_typescript::TypeScriptFrontend as &dyn LanguageFrontend,
            "a.ts",
        ),
        (&lang_javascript::JavaScriptFrontend, "a.js"),
    ] {
        assert_eq!(scopes(frontend, name, script), expected);
    }
}

#[test]
fn the_name_of_a_call_leaves_out_the_code_before_it() {
    let source = "stream.on('data', (chunk) => { a() }).on('end', () => { b() });\n\
        test.each([[1, 2]])('adds %i', () => { c() });\n\
        db.query(`a ${id}`, () => { d() });\n\
        app.router.get(`/users`, () => { e() });\n\
        it('1) a (b', () => { f() });\nit('(a) => b', () => { g() });\nit('f(<A>)', () => { h() });\n";
    let mut names = scopes(&lang_javascript::JavaScriptFrontend, "a.js", source);
    names.sort();
    let expected = [
        "",
        "app.router.get(/users)",
        "it(1 a b)",
        "it(a = b)",
        "it(f(<A>))",
        "on(end)",
        "stream.on(data)",
        "test.each(adds %i)",
    ];
    assert_eq!(names, expected.map(|scope| format!("{scope}/<anonymous>")));
}
