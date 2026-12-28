//! Only real operators add to the complexity of a function.

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, SourceFile};

fn complexity(frontend: &dyn LanguageFrontend, source: &str) -> u32 {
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
    facts.functions[0].cyclomatic_complexity
}

/// Each body has a string that says "or" and "and", one comparison around a
/// condition, and one chain of two operators: 1 + 1 + 2.
#[test]
fn operators_count_once_and_words_do_not() {
    let braces = "a = \"x or \" + b + \" and && \" + c; d = (a == (b || c)); e = a && b && c;";
    let c_like = [
        (&lang_typescript::TypeScriptFrontend as &dyn LanguageFrontend, format!("function f() {{ {braces} }}")),
        (&lang_javascript::JavaScriptFrontend, format!("function f() {{ {braces} }}")),
        (&lang_java::JavaFrontend, format!("class A {{ void f() {{ {braces} }} }}")),
        (&lang_csharp::CSharpFrontend, format!("class A {{ void F() {{ {braces} }} }}")),
        (&lang_c::CFrontend, format!("void f() {{ {braces} }}")),
        (&lang_cpp::CppFrontend, format!("void f() {{ {braces} }}")),
        (&lang_go::GoFrontend, format!("package a\nfunc f() {{ {braces} }}")),
        (&lang_rust::RustFrontend, format!("fn f() {{ {braces} }}")),
        (&lang_python::PythonFrontend, "def f():\n    a = 'x or ' + b + ' and '\n    d = a == (b or c)\n    e = a and b and c\n".to_string()),
    ];
    for (frontend, source) in c_like {
        assert_eq!(complexity(frontend, &source), 4, "{}", frontend.id());
    }
    let words = "void f() { d = a and b or c; }";
    assert_eq!(complexity(&lang_cpp::CppFrontend, words), 3);
}
