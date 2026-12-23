use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "any-like, constraint, func adapter",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r"package p
type Any interface{}
type Num interface{ ~int | ~float64 }
type H interface{ Serve(x int) }
type HF func(x int)
func (f HF) Serve(x int) { f(x) }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "constraint that also has a method",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r"package p
type StrInt interface{ ~int; String() string }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "interface embedding, generic interface",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r"package p
type R interface{ Read() int }
type RW interface{ R; Write(x int) }
type F struct{}
func (F) Read() int { return 0 }
func (F) Write(x int) {}
type Repo[T any] interface{ Get(id int) T }
type Mem[T any] struct{}
func (m *Mem[T]) Get(id int) T { var t T; return t }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "ordinary lonely interface",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r"package p
type Port interface{ Save(x int) error }
",
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "methods of embedded library types",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r#"package p

import (
	"bytes"
	"sync"
)

type Locker interface { Lock(); Unlock() }
type Guard struct { sync.Mutex }
type Sink interface { Write(p []byte) (int, error) }
type Buffer struct { *bytes.Buffer }
"#,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a mutex gives a struct no other method",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r#"package p

import "sync"

type Port interface{ Save(x int) error }
type Cache struct {
	sync.Mutex
	items map[string]int
}
"#,
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "constraint embedded in another",
        min: 1,
        files: &[
            (
                "go.mod",
                r"module example.com/p

go 1.22
",
            ),
            (
                "src/p/p.go",
                r"package p
type N interface{ ~int }
type S interface{ N; Name() string }
",
            ),
        ],
        reported: &[],
    },
];
