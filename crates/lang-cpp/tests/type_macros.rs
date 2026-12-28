//! Types with a macro between the keyword and the name, such as an export macro.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, TypeKind,
};
use lang_cpp::CppFrontend;

fn extract(contents: &str) -> LanguageFacts {
    let file = SourceFile {
        path: "/project/src/sink.hpp".into(),
        relative_path: "src/sink.hpp".into(),
        language: LanguageId::cpp(),
        contents: contents.to_string(),
    };
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files: vec![file.clone()],
        with_tests: false,
    };
    CppFrontend.extract(&cx, &[file]).expect("extract")
}

fn types(facts: &LanguageFacts) -> Vec<(&str, TypeKind, u32)> {
    let types = facts.types.iter();
    types
        .map(|ty| (ty.qualified_name.as_str(), ty.kind, ty.line))
        .collect()
}

fn functions(facts: &LanguageFacts) -> Vec<(&str, u32)> {
    let functions = facts.functions.iter();
    functions.map(|it| (it.name.as_str(), it.line)).collect()
}

#[test]
fn a_class_with_an_export_macro_is_a_type() {
    let facts = extract(
        r#"#define MYLIB_EXPORT __attribute__((visibility("default")))
class MYLIB_EXPORT Sink {
public:
    virtual ~Sink() = default;
    virtual void write(const char* text) = 0;
};
class MYLIB_EXPORT FileSink : public Sink { public: void write(const char* text) override; };
"#,
    );
    assert_eq!(
        types(&facts),
        [
            ("Sink", TypeKind::AbstractClass, 2),
            ("FileSink", TypeKind::Class, 7)
        ]
    );
    let [sink, file_sink] = &facts.types[..] else {
        panic!("two types");
    };
    assert!(sink.is_contract && file_sink.is_concrete);
    let [implementation] = &facts.implementations[..] else {
        panic!("{:?}", facts.implementations);
    };
    assert_eq!(implementation.implementor, file_sink.id);
    assert_eq!(implementation.contract, sink.id);
    assert_eq!(functions(&facts), []);
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn every_head_of_a_type_may_have_a_macro() {
    let facts = extract(
        r"struct MYLIB_EXPORT Options { int level; };
class MYLIB_EXPORT Fast final : public Sink { public: void write() override; };
class MYLIB_EXPORT Sealed final { int code; };
class MYLIB_EXPORT Both : public Sink, private Other<int> { };
union MYLIB_EXPORT Value { int i; float f; };
class [[nodiscard]] Result { int code; };
class __declspec(dllexport) Win { int code; };
template <typename T> class MYLIB_EXPORT Box { T value; };
class MYLIB_EXPORT Spread  // over three lines
    : public Sink
{
};
namespace n {
class MYLIB_EXPORT Outer {
public:
    class MYLIB_EXPORT Inner : public Sink { };
    struct MYLIB_EXPORT Part { int a; };
};
class Plain {
    class MYLIB_EXPORT Inner : public Sink { };
    struct MYLIB_EXPORT Part { int a; };
};
}
",
    );
    assert_eq!(
        types(&facts),
        [
            ("Options", TypeKind::Struct, 1),
            ("Fast", TypeKind::Class, 2),
            ("Sealed", TypeKind::Class, 3),
            ("Both", TypeKind::Class, 4),
            ("Value", TypeKind::Union, 5),
            ("Result", TypeKind::Class, 6),
            ("Win", TypeKind::Class, 7),
            ("Box", TypeKind::Class, 8),
            ("Spread", TypeKind::Class, 9),
            ("n::Outer", TypeKind::Class, 14),
            ("n::Outer::Inner", TypeKind::Class, 16),
            ("n::Outer::Part", TypeKind::Struct, 17),
            ("n::Plain", TypeKind::Class, 19),
            ("n::Plain::Inner", TypeKind::Class, 20),
            ("n::Plain::Part", TypeKind::Struct, 21),
        ]
    );
    assert_eq!(functions(&facts), []);
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn the_members_of_a_type_with_a_macro_are_read() {
    let facts = extract(
        r"class Repo;
class Sink;
class Q_CORE_EXPORT Service : public Base {
public:
    Service(Repo& repo, Sink& sink) : repo_(repo), sink_(sink) {}
    ~Service() override;
    int run() const {
        return 1;
    }
private:
    Repo& repo_;
    Sink& sink_;
};
",
    );
    assert_eq!(types(&facts), [("Service", TypeKind::Class, 3)]);
    let [injection] = &facts.injections[..] else {
        panic!("{:?}", facts.injections);
    };
    assert_eq!(injection.type_id, facts.types[0].id);
    assert_eq!(injection.collaborators, ["Repo", "Sink"]);
    assert_eq!(functions(&facts), [("Service", 5), ("run", 7)]);
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn variables_and_functions_with_two_names_stay() {
    let facts = extract(
        r"struct Point make_point(int x) {
    struct Point p{x, x};
    return p;
}
struct sockaddr_in addr{};
class Registry registry{};
void poll_all() {
    for (struct pollfd fd : fds) {
        use(fd);
    }
}
",
    );
    assert_eq!(types(&facts), []);
    assert_eq!(functions(&facts), [("make_point", 1), ("poll_all", 7)]);
    assert_eq!(facts.diagnostics, []);
}
