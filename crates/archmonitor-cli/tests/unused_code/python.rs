use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a method of another class with the same name is no use",
        files: &[(
            "src/shop/cart.py",
            r#"class Cart:
    def total(self):
        return 1

class Order:
    def total(self):
        return 2

def show(order: Order):
    print(order.total())

if __name__ == "__main__":
    show(Order())
"#,
        )],
        reported: &["src/shop.Cart.total"],
    },
    Case {
        name: "decorators, special methods, properties, and names in text",
        files: &[(
            "src/shop/cart.py",
            r#"@app.route("/")
def index():
    pass

def by_name():
    pass

def unused():
    pass

class Cart:
    def __len__(self):
        return 0

    @property
    def size(self):
        return 1

    @app.task
    def wrapped(self):
        return 1

getattr(Cart(), "size")
HANDLERS = {"first": "by_name"}
"#,
        )],
        reported: &["src/shop.unused"],
    },
    Case {
        name: "a name of a variable is no use of a method",
        files: &[(
            "src/shop/cart.py",
            r#"class Cart:
    def total(self):
        return 1

    def size(self):
        return 1

def show():
    total = 1
    print(total)

show()
Cart().size()
"#,
        )],
        reported: &["src/shop.Cart.total"],
    },
    Case {
        name: "a class attribute and a parameter may hold a function",
        files: &[(
            "src/shop/cart.py",
            r#"def fallback(value):
    return value

def other(value):
    return value

class Cart:
    convert = fallback

    def use(self, convert=None):
        return convert or self.convert

Cart().use()
"#,
        )],
        reported: &["src/shop.other"],
    },
    Case {
        name: "a function of another module with the same name is no use",
        files: &[
            (
                "src/shop/cart.py",
                r##"def size():
    return 1

def name():
    return 1

def open():
    return 1
"##,
            ),
            (
                "src/shop/order.py",
                r##"def size():
    return 1

def name():
    return 1
"##,
            ),
            (
                "src/shop/page.py",
                r##"from shop import order
from .order import name as order_name
import shop.order as o
open('a')
order.size()
o.size()
order_name()
"##,
            ),
        ],
        reported: &["src/shop.size", "src/shop.name", "src/shop.open"],
    },
    Case {
        name: "a module may have the function of another one",
        files: &[
            (
                "src/shop/cart/__init__.py",
                r##"from .parts import size
from .more import *
"##,
            ),
            (
                "src/shop/cart/parts.py",
                r##"def size():
    return 1
"##,
            ),
            (
                "src/shop/cart/more.py",
                r##"def name():
    return 1
"##,
            ),
            (
                "src/other/cart.py",
                r##"def size():
    return 2

def name():
    return 2
"##,
            ),
            (
                "src/shop/page.py",
                r##"from shop import cart
cart.size()
from shop.cart import name
name()
"##,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "an import in a function is only for that function",
        files: &[
            (
                "src/shop/cart.py",
                r##"def size():
    return 1
"##,
            ),
            (
                "src/shop/order.py",
                r##"def size():
    return 1
"##,
            ),
            (
                "src/shop/page.py",
                r##"from shop.cart import *

def first():
    from shop.order import size
    return size()

def second():
    return size()

first()
second()
"##,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "an import that may fail has a function in its place",
        files: &[
            (
                "src/shop/fast.py",
                r##"def size():
    return 1
"##,
            ),
            (
                "src/shop/slow.py",
                r##"def size():
    return 1
"##,
            ),
            (
                "src/shop/page.py",
                r##"try:
    from fastsize import size
except ImportError:
    def size():
        return 1

try:
    from .fast import size as any_size
except ImportError:
    from .slow import size as any_size
size()
any_size()
"##,
            ),
        ],
        reported: &[],
    },
];
