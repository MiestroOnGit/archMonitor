//! Once a linked call identifies a helper, the absence of testing words in
//! that file must not hide its body or the declaration token.
use archmonitor_plugin_api::{LanguageFrontend, SourceFile};

fn helper(frontend: &dyn LanguageFrontend, name: &str, code: &str) -> SourceFile {
    SourceFile {
        language: frontend.id(),
        path: name.into(),
        relative_path: name.into(),
        contents: code.into(),
    }
}

#[test]
fn helper_bodies_keep_the_original_declaration_and_forwarded_call() {
    let cases: &[(&dyn LanguageFrontend, &str, &str)] = &[
        (
            &lang_java::JavaFrontend,
            "A.java",
            "class A { void run() { next(); } }",
        ),
        (
            &lang_csharp::CSharpFrontend,
            "A.cs",
            "class A { void run() { next(); } }",
        ),
        (
            &lang_kotlin::KotlinFrontend,
            "a.kt",
            "fun run() { next() }\n",
        ),
        (
            &lang_go::GoFrontend,
            "a.go",
            "package a\nfunc run() { next() }\n",
        ),
        (
            &lang_python::PythonFrontend,
            "a.py",
            "def run():\n    next()\n",
        ),
        (&lang_rust::RustFrontend, "a.rs", "fn run() { next(); }"),
        (&lang_c::CFrontend, "a.c", "void run(void) { next(); }"),
        (&lang_cpp::CppFrontend, "a.cpp", "void run() { next(); }"),
        (
            &lang_javascript::JavaScriptFrontend,
            "a.js",
            "function run() { next(); }",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "a.ts",
            "function run() { next(); }",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "a.vue",
            "<template>🍐</template>\r\n<script>function run() { next(); }</script>",
        ),
        (
            &lang_typescript::TypeScriptFrontend,
            "a.svelte",
            "<div>🍐</div>\r\n<script>function run() { next(); }</script>",
        ),
    ];
    for &(frontend, path, code) in cases {
        let file = helper(frontend, path, code);
        let bodies = frontend.helper_bodies(&file).unwrap();
        let run = bodies
            .iter()
            .find(|fact| fact.name == "run")
            .unwrap_or_else(|| panic!("{path}: {bodies:?}"));
        assert!(!run.is_test, "{path}");
        let span = run.declaration.clone().unwrap_or_else(|| panic!("{path}"));
        assert_eq!(&code[span], "run", "{path}");
        assert_eq!(run.call_sites.len(), 1, "{path}");
        assert_eq!(&code[run.call_sites[0].bytes.clone()], "next", "{path}");
    }
}

#[test]
fn java_helper_can_assert_without_any_test_annotations() {
    let frontend = lang_java::JavaFrontend;
    let file = helper(
        &frontend,
        "A.java",
        "class A { void run() { assertEquals(3, total()); } }",
    );
    let bodies = frontend.helper_bodies(&file).unwrap();
    assert_eq!(bodies[0].assertions[0].text, "assertEquals(3,total())");
}

#[test]
fn a_broken_helper_is_not_an_empty_body() {
    let frontend = lang_typescript::TypeScriptFrontend;
    let file = helper(&frontend, "cart.ts", "function verify( {");
    assert!(frontend.helper_bodies(&file).is_none());
}
