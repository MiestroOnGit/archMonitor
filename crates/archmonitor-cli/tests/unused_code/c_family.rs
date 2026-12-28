use super::Case;

pub(crate) const C: &[Case] = &[Case {
    name: "a prototype is no use, and a pointer to a function is one",
    files: &[
        (
            "src/shop.h",
            "int total(int tax);\nint drop(int count);\nvoid on_close(void);\n",
        ),
        (
            "src/shop.c",
            "#include \"shop.h\"\nint total(int tax) { return tax; }\nint drop(int count) { return count; }\nvoid on_close(void) {}\n",
        ),
        (
            "src/main.c",
            "#include \"shop.h\"\nint main(void) {\n    atexit(on_close);\n    return total(1);\n}\n",
        ),
    ],
    reported: &["drop(int)"],
}];

pub(crate) const CPP: &[Case] = &[
    Case {
        name: "a method of another class with the same name is no use",
        files: &[
            (
                "src/shop.h",
                "namespace shop {\nclass Cart {\npublic:\n    int total() const;\n};\nclass Order {\npublic:\n    int total() const;\n};\n}\n",
            ),
            (
                "src/shop.cpp",
                "#include \"shop.h\"\nnamespace shop {\nint Cart::total() const { return 1; }\nint Order::total() const { return 2; }\n}\n",
            ),
            (
                "src/main.cpp",
                "#include \"shop.h\"\nint main() {\n    shop::Order order;\n    return order.total();\n}\n",
            ),
        ],
        reported: &["shop::Cart::total()"],
    },
    Case {
        name: "overrides, operators, and what Qt calls by its name",
        files: &[(
            "src/main.cpp",
            r"struct Price {
    virtual ~Price() {}
    virtual int amount() { return 0; }
    virtual int unused() { return 0; }
};
struct Fixed : Price {
    int amount() override { return 1; }
    int unused() override { return 1; }
    bool operator==(const Fixed &other) const { return true; }
};
class Window : public QWidget {
    Q_OBJECT
public:
    Q_INVOKABLE void reload() {}
};
int helper() { return 1; }
int main() {
    Price *price = new Fixed();
    return price->amount();
}
",
        )],
        reported: &["Price::unused()", "helper()"],
    },
    Case {
        name: "constructors, fixtures of tests, and services of a bus",
        files: &[(
            "src/main.cpp",
            r#"class Cart {
public:
    Cart() : m_size(measure()) { clear(); }
    int measure() { return 1; }
    void clear() {}
    void unused() {}
private:
    int m_size;
};
class Player : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.shop.Player")
public Q_SLOTS:
    void Play() {}
};
struct CartTest {
    void prepare() {}
};
TEST_F(CartTest, works) { prepare(); }
extern "C" void plugin_start() {}
int main() { Cart cart; Player player; return 0; }
"#,
        )],
        reported: &["Cart::unused()"],
    },
    Case {
        name: "a function of another namespace with the same name is no use",
        files: &[
            (
"src/cart.hpp",
 r##"namespace cart {
inline int size() { return 1; }
int name();
int last();
}
"##,
),
            (
"src/cart.cpp",
 r##"#include "cart.hpp"
int cart::name() { return 1; }
int cart::last() { return 1; }
"##,
),
            (
"src/order.hpp",
 r##"namespace shop::order {
inline int size() { return 1; }
inline int name() { return 1; }
inline namespace v1 {
inline int last() { return 1; }
}
}
"##,
),
            (
"src/main.cpp",
 r##"#include "cart.hpp"
#include "order.hpp"
namespace o = shop::order;
int main() { return shop::order::size() + o::name() + shop::order::last(); }
"##,
),
        ],
        reported: &["cart::name()", "cart::last()", "cart::size()"],
    },
    Case {
        name: "a namespace may have the function of another one",
        files: &[
            (
"src/cart.hpp",
 r##"namespace cart {
inline int size(int a) { return a; }
inline int name(int a) { return a; }
}
"##,
),
            (
"src/order.hpp",
 r##"#include "cart.hpp"
namespace order {
using cart::size;
using namespace cart;
inline int size() { return 1; }
inline int sum(int a) { return size(a); }
}
namespace other::order {
inline int name(int a) { return a; }
}
"##,
),
            (
"src/main.cpp",
 r##"#include "order.hpp"
using namespace other;
int main() { return order::size(1) + order::size() + order::name(1) + order::sum(1); }
"##,
),
        ],
        reported: &[],
    },
];
