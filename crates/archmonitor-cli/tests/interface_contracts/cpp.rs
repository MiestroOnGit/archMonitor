use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "override declared in header, defined in .cpp",
        min: 1,
        files: &[
            (
                "src/a/a.hpp",
                r"struct P { virtual ~P() = default; virtual int get() = 0; };
class M : public P { public: int get() override; };
",
            ),
            (
                "src/a/a.cpp",
                r#"#include "a.hpp"
int M::get() { return 1; }
"#,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "interface -> abstract -> concrete",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; virtual int put() = 0; };
struct B : P { int get() override { return 1; } };
struct C : B { int put() override { return 1; } };
",
        )],
        reported: &[],
    },
    Case {
        name: "empty subclass of a full implementation",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; };
struct C : P { int get() override { return 1; } };
struct D : C { };
",
        )],
        reported: &[],
    },
    Case {
        name: "CRTP, concept",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"template <class D> class Base { public: void go() { static_cast<D*>(this)->run(); } };
template <class T> concept Runs = requires(T t) { t.run(); };
",
        )],
        reported: &[],
    },
    Case {
        name: "template base",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"template <class T> struct Repo { virtual T get() = 0; };
struct Ints : Repo<int> { int get() override { return 1; } };
",
        )],
        reported: &[],
    },
    Case {
        name: "ordinary lonely abstract class",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; };
",
        )],
        reported: &["P"],
    },
    Case {
        name: "mock with MOCK_METHOD",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; };
class M : public P { public: MOCK_METHOD(int, get, (), (override)); };
",
        )],
        reported: &[],
    },
    Case {
        name: "pure virtual destructor",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual ~P() = 0; };
struct C : P { };
",
        )],
        reported: &[],
    },
    Case {
        name: "subclass leaves one method pure",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; virtual int put() = 0; };
struct B : P { int get() override; };
",
        )],
        reported: &["B", "P"],
    },
    Case {
        name: "override inside #ifdef",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; };
struct C : P {
#ifdef X
  int get() override;
#else
  int get() override { return 2; }
#endif
};
",
        )],
        reported: &[],
    },
    Case {
        name: "mixin supplies the method",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct P { virtual int get() = 0; };
struct Mix { virtual int get() { return 1; } };
struct C : Mix, P { using Mix::get; };
",
        )],
        reported: &[],
    },
    Case {
        name: "operator() and const overloads",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"struct F { virtual int operator()(int x) const = 0; };
struct G : F { int operator()(int x) const override; };
",
        )],
        reported: &[],
    },
    Case {
        name: "classes with an export macro",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"class MYLIB_EXPORT Sink { public: virtual ~Sink() = default; virtual void write(int x) = 0; };
class MYLIB_EXPORT FileSink final : public Sink { public: void write(int x) override; };
struct MYLIB_EXPORT Lonely { virtual int get() = 0; };
",
        )],
        reported: &["Lonely"],
    },
    Case {
        name: "one class per #if branch",
        min: 1,
        files: &[(
            "src/a/a.hpp",
            r"#ifdef X
struct P { virtual int get() = 0; };
#else
struct P { virtual long get() = 0; };
#endif
struct C : P { int get() override; };
",
        )],
        reported: &[],
    },
];
