use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "annotation class, fun interface",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
annotation class Audited
fun interface Rule { fun test(s: String): Boolean }
",
        )],
        reported: &[],
    },
    Case {
        name: "external interface",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
external interface Props {
    var name: String
}
",
        )],
        reported: &[],
    },
    Case {
        name: "companion object implements interface",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
interface Factory {
    fun make(): Int
}
class Car {
    companion object : Factory {
        override fun make() = 1
    }
}
",
        )],
        reported: &[],
    },
    Case {
        name: "expect/actual abstract class",
        min: 1,
        files: &[
            (
                "src/a/A.kt",
                r"package a
expect abstract class Platform {
    fun x()
}
class Impl : Platform()
",
            ),
            (
                "src/a/B.kt",
                r"package a
actual abstract class Platform {
    actual fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "expect interface / actual typealias",
        min: 1,
        files: &[
            (
                "src/a/A.kt",
                r"package a
expect interface Lock {
    fun lock()
}
",
            ),
            (
                "src/a/B.kt",
                r"package a
actual typealias Lock = java.util.concurrent.locks.Lock
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "sealed interface with data object",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
sealed interface S
data object One : S
enum class E : S { X }
",
        )],
        reported: &[],
    },
    Case {
        name: "delegation and object expression",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
interface P {
    fun x()
}
interface Q {
    fun y()
}
class D(p: P) : P by p
val q = object : Q {
    override fun y() {}
}
",
        )],
        reported: &[],
    },
    Case {
        name: "ordinary lonely interface",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
interface Port {
    fun x()
}
",
        )],
        reported: &["Port"],
    },
    Case {
        name: "named companion, companion in interface",
        min: 1,
        files: &[(
            "src/a/A.kt",
            r"package a
interface F {
    fun m(): Int
}
interface G {
    fun m(): Int
}
class C {
    companion object Key : F {
        override fun m() = 1
    }
}
interface H {
    companion object : G {
        override fun m() = 1
    }
}
",
        )],
        reported: &["H"],
    },
    Case {
        name: "lonely expect/actual interface",
        min: 1,
        files: &[
            (
                "src/a/A.kt",
                r"package a
expect interface P {
    fun x()
}
",
            ),
            (
                "src/a/B.kt",
                r"package a
actual interface P {
    actual fun x()
}
",
            ),
        ],
        reported: &["P"],
    },
    Case {
        name: "expect and actual count as one",
        min: 2,
        files: &[
            (
                "src/a/A.kt",
                r"package a
interface P {
    fun x()
}
expect class C : P
",
            ),
            (
                "src/a/B.kt",
                r"package a
actual class C : P {
    actual override fun x() {}
}
",
            ),
            (
                "src/a/C.kt",
                r"package a
actual class C : P {
    actual override fun x() {}
}
",
            ),
        ],
        reported: &["P"],
    },
];
