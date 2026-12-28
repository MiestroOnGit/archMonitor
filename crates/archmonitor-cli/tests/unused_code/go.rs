use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a method of another type with the same name is no use",
        files: &[
            ("src/go.mod", "module example.com/shop\n"),
            (
                "src/main.go",
                r"package main

type Cart struct{}
type Order struct{}

func (c *Cart) Total() int  { return 1 }
func (o *Order) Total() int { return 2 }

func main() {
	order := &Order{}
	order.Total()
}
",
            ),
        ],
        reported: &["src.Cart.Total"],
    },
    Case {
        name: "a function belongs to its package",
        files: &[
            ("src/go.mod", "module example.com/shop\n"),
            (
                "src/main.go",
                r#"package main

import "example.com/shop/order"

func main() { order.Start() }
"#,
            ),
            ("src/cart/cart.go", "package cart\n\nfunc Start() {}\n"),
            ("src/order/order.go", "package order\n\nfunc Start() {}\n"),
        ],
        reported: &["src/cart.Start"],
    },
    Case {
        name: "a type need not name the interface that it fits",
        files: &[
            ("src/go.mod", "module example.com/shop\n"),
            (
                "src/main.go",
                r"package main

type price interface{ amount() int }
type fixed struct{}

func (f fixed) amount() int { return 1 }
func (f fixed) other() int  { return 1 }

func show(p price) { p.amount() }

func main() { show(fixed{}) }
",
            ),
        ],
        reported: &["src.fixed.other"],
    },
    Case {
        name: "a function of an import is one of the package with that path",
        files: &[
            ("src/go.mod", "module example.com/shop\n"),
            (
                "src/main.go",
                r#"package main

import (
	"strings"

	first "example.com/shop/cart"
)

func main() {
	first.Open()
	strings.Fields("")
}
"#,
            ),
            (
                "src/cart/cart.go",
                "package cart\n\nfunc Open() {}\n\nfunc Fields() {}\n",
            ),
            ("src/order/order.go", "package order\n\nfunc Open() {}\n"),
        ],
        reported: &["src/cart.Fields", "src/order.Open"],
    },
    Case {
        name: "tests, exports for C, and functions as values",
        files: &[
            ("src/go.mod", "module example.com/shop\n"),
            (
                "src/main.go",
                r#"package main

import "net/http"

type server struct{}

func (s *server) index(w http.ResponseWriter, r *http.Request) {}
func (s *server) other(w http.ResponseWriter, r *http.Request) {}
func (s *server) ServeHTTP(w http.ResponseWriter, r *http.Request) {}

func init() {}

func main() {
	s := &server{}
	http.HandleFunc("/", s.index)
	http.Handle("/", s)
}
"#,
            ),
            (
                "src/main_test.go",
                "package main\n\nimport \"testing\"\n\nfunc TestIndex(t *testing.T) {}\n",
            ),
        ],
        reported: &["src.server.other"],
    },
    Case {
        name: "a plain name is one of the package itself",
        files: &[
            (
                "src/go.mod",
                r##"module example.com/shop
"##,
            ),
            (
                "src/cart/cart.go",
                r##"package cart

func size() {}

func max() {}

func Open() {}
"##,
            ),
            (
                "src/order/order.go",
                r##"package order

func size() {}
"##,
            ),
            (
                "src/order/more.go",
                r##"package order

func Open() {
	size()
	_ = max(1, 2)
}
"##,
            ),
            (
                "src/dot/dot.go",
                r##"package dot

func All() {}
"##,
            ),
            (
                "src/main.go",
                r##"package main

import (
	"example.com/shop/order"
	. "example.com/shop/dot"
)

func main() {
	order.Open()
	All()
}
"##,
            ),
        ],
        reported: &["src/cart.size", "src/cart.max", "src/cart.Open"],
    },
    Case {
        name: "the package of a directory with another name",
        files: &[
            (
                "src/go.mod",
                r##"module example.com/shop
"##,
            ),
            (
                "src/shop.go",
                r##"package shop

func Open() {}
"##,
            ),
            (
                "src/x/shop/shop.go",
                r##"package shop

func Open() {}
"##,
            ),
            (
                "src/cmd/main.go",
                r##"package main

import "example.com/shop"

func main() {
	shop.Open()
}
"##,
            ),
        ],
        reported: &[],
    },
];
