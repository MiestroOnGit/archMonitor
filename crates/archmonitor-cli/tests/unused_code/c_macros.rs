//! What the macros of C and C++ do with the names of functions.

use super::Case;

pub(crate) const C: &[Case] = &[
    Case {
        name: "a macro puts the name together",
        files: &[(
            "src/main.c",
            r"#define COMMANDS(V) V(open) \
    V(close)
#define ENTRY(name) { #name, cmd_##name },
#define RUN(kind) kind ## _run()
#define WIDE(text) L##text
#define TRACE(...) log(0, ##__VA_ARGS__)
#define MIDDLE(from, to) from_##from##_to_##to
static int cmd_open(void) { return 1; }
static int cmd_close(void) { return 1; }
static int cmd_delete(void) { return 1; }
static int fast_run(void) { return 1; }
static int slow_run(void) { return 1; }
static int from_a_to_b(void) { return 1; }
static int from_a(void) { return 1; }
static int List(void) { return 1; }
struct command commands[] = { COMMANDS(ENTRY) };
int main(void) { return RUN(fast) + MIDDLE(a, b)(); }
",
        )],
        reported: &["cmd_delete()", "slow_run()", "from_a()", "List()"],
    },
    Case {
        // The grammar takes `hidden` for a part of the macro, so nothing tells about it.
        name: "a call of a macro is no function",
        files: &[(
            "src/main.c",
            r"IMPLEMENT_FUNCTIONS(CART)
IMPLEMENT_FUNCTIONS(ORDER)

static int hidden(void) { return 1; }
static int unused(void) { return 1; }

DECLARE_FUNCTIONS_name(CART, ORDER)

int main(void) { return 0; }
",
        )],
        reported: &["unused()"],
    },
    Case {
        name: "a type alias declares a function, and a table names it",
        files: &[
            (
                "src/tables.c",
                r##"#include "shop.h"
handler_fn on_open;
extern handler_fn on_close;
struct entry entries[] = { { "open", on_open }, { "close", on_close } };
SEQUENCE_ref(ORDER, on_order) = { 1 };
"##,
            ),
            (
                "src/shop.c",
                r##"#include "shop.h"
#include "tables.inc"
int on_open(int a) { return a; }
int on_close(int a) { return a; }
int on_order(int a) { return a; }
int on_include(int a) { return a; }
int on_nested(int a) { return a; }
int on_nothing(int a) { return a; }
"##,
            ),
            (
                "src/tables.inc",
                "#include \"more/nested.def\"\nint first = on_include(1);\n",
            ),
            ("src/more/nested.def", "ENTRY(on_nested)\n"),
        ],
        reported: &["on_nothing(int)"],
    },
];

pub(crate) const CPP: &[Case] = &[
    Case {
        name: "arguments that look like types",
        files: &[(
            "src/main.cpp",
            r"#include <vector>
static std::vector<int> split(int text) { return {}; }
static int text() { return 1; }
static int output() { return 1; }
template <typename T> std::vector<int> wrap(int text) { return {}; }
struct Shop {
    static std::vector<int> items(int text, int more) { return {}; }
    static std::vector<int> orders(int text, int more) { return {}; }
};
static int unused() { return 1; }
static constexpr int mask(int bits) { return bits; }
template <int A> struct Mask {};
using Third = Mask<mask(3)>;
template <int... A> using Any = Mask<mask(A...)>;
int main() {
    std::vector<int> lines(split(text));
    std::vector<int> others(output());
    std::vector<int> items(Shop::items(text, more));
    std::vector<int> wrapped(wrap<int>(text));
    return 0;
}
",
        )],
        reported: &["Shop::orders(int, int)", "unused()"],
    },
    Case {
        name: "a macro in a head, in the arguments, or in front of a condition",
        files: &[(
            "src/main.cpp",
            r#"class API Graph final : public BASE(Object) {
public:
    bool has_loop() { return true; }
    bool has_block() { return true; }
};
struct Reader {
    bool first(int a) { return true; }
    bool second(int a) { return true; }
    bool third(int a) { return true; }
    int read(int a) {
        if (a < __ count()) COMMENT("locals");
        if (first(a)) {
            return second(a CHECK_FAILED);
        }
        return 0;
    }
};
int main() {
    Graph *graph = nullptr;
    Reader reader;
    return graph->has_loop() + reader.read(1);
}
"#,
        )],
        reported: &["has_block()", "Reader::third(int)"],
    },
    Case {
        name: "a calling convention in front of the class",
        files: &[(
            "src/main.cpp",
            r"struct Zone {
    static Zone *get(int a);
    static Zone *create(int a);
    static Zone *drop(int a);
};
Zone * API_CALL
Zone::get(int a) { return create(a); }
Zone * API_CALL
Zone::create(int a) { return nullptr; }
Zone * API_CALL
Zone::drop(int a) { return nullptr; }
int main() { return Zone::get(1) == nullptr; }
",
        )],
        reported: &["Zone::drop(int)"],
    },
    Case {
        name: "a macro has the receiver, and another one the type",
        files: &[(
            "src/main.cpp",
            r"#define LOG(on, call) do { if (on) logger()->call; } while (false)
#define DECLARE(name) using Optional##name = Optional<name>;
struct Logger {
    void Event(int a) {}
    void Other(int a) {}
};
struct Cart {
    int total() { return 1; }
    int size() { return 1; }
};
DECLARE(Cart)
Logger *logger();
int sum(OptionalCart cart, std::vector<int> other) { return cart->total() + other.size(); }
int main() {
    LOG(true, Event(1));
    return sum({}, {});
}
",
        )],
        reported: &["Logger::Other(int)", "Cart::size()"],
    },
    Case {
        name: "a macro stands for the receiver",
        files: &[(
            "src/main.cpp",
            r"#define __ masm->
struct Assembler {
    void Load(int a, int b) {}
    void Move(int a) {}
    void Jump() {}
    void Halt() {}
    void Skip(int a) {}
    void Unused() {}
};
void generate(Assembler *masm, int a) {
    __ Load(a, 5);
    __ Move(a);
    __ Jump();
    if (a) __ Halt();
    else
        __ Skip(a + 1);
}
int main() { generate(nullptr, 1); }
",
        )],
        reported: &["Assembler::Unused()"],
    },
    Case {
        name: "a list of names in another file calls the methods",
        files: &[
            (
                "src/kinds.h",
                "#pragma once\nclass Kinds;\n#define KINDS(V) V(Loop) V(Block)\n",
            ),
            (
                "src/main.cpp",
                r##"#include "kinds.h"
struct Visitor {
    void VisitLoop() {}
    void VisitBlock() {}
    void VisitNothing() {}
    void Visit(int kind) {
        switch (kind) {
#define CASE(type)   \
    case k##type:    \
        return Visit##type();
            KINDS(CASE)
#undef CASE
        }
    }
};
int main() { Visitor().Visit(1); }
"##,
            ),
        ],
        reported: &["Visitor::VisitNothing()"],
    },
];
