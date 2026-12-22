//! Implementations across the border between Java and Kotlin.

use super::Case;

/// `a.Port` in each language.
pub(super) const JAVA_PORT: &str = r"package a;
public interface Port { void x(); }
";
pub(super) const KOTLIN_PORT: &str = r"package a
interface Port {
    fun x()
}
";

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "Java interface, Kotlin class of the same package",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/C.kt",
                r"package a
class C : Port {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "Java interface, Kotlin class with an import",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/C.kt",
                r"package b
import a.Port
class C : Port {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "Kotlin interface, Java class of the same package",
        min: 1,
        files: &[
            ("src/a/Port.kt", KOTLIN_PORT),
            (
                "src/a/C.java",
                r"package a;
public class C implements Port { public void x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "Kotlin interface, Java class with a wildcard import",
        min: 1,
        files: &[
            ("src/a/Port.kt", KOTLIN_PORT),
            (
                "src/b/C.java",
                r"package b;
import a.*;
public class C implements Port { public void x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a chain through both languages",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/Base.kt",
                r"package a
abstract class Base : Port
",
            ),
            (
                "src/b/C.java",
                r"package b;
import a.Base;
public class C extends Base { public void x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a chain that ends in an abstract class",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/Base.kt",
                r"package a
abstract class Base : Port
",
            ),
        ],
        reported: &["a.Base", "a.Port"],
    },
    Case {
        name: "no implementer in either language",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/Other.kt",
                r"package a
interface Other
",
            ),
            (
                "src/b/Port.kt",
                r"package b
class Port
class C : Port()
",
            ),
        ],
        reported: &["a.Other", "a.Port"],
    },
    Case {
        name: "anonymous classes and companion objects",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/Other.kt",
                r"package a
interface Other {
    fun x()
}
",
            ),
            (
                "src/a/Use.java",
                r"package a;
class Use { Other o = new Other() { public void x() {} }; }
",
            ),
            (
                "src/a/C.kt",
                r"package a
class C {
    companion object : Port {
        override fun x() {}
    }
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "generic interfaces",
        min: 1,
        files: &[
            (
                "src/a/Repo.java",
                r"package a;
public interface Repo<T> { T get(); }
",
            ),
            (
                "src/a/C.kt",
                r#"package a
class C : Repo<String> {
    override fun get() = ""
}
"#,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "annotations and functional interfaces stay exempt",
        min: 1,
        files: &[
            (
                "src/a/Audited.java",
                r"package a;
public @interface Audited {}
",
            ),
            (
                "src/a/Rule.java",
                r"package a;
@FunctionalInterface
public interface Rule { boolean test(String s); }
",
            ),
            (
                "src/a/Use.kt",
                r"package a
val r = Rule { it.isEmpty() }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a functional interface passes its implementers on",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/Rule.java",
                r"package a;
@FunctionalInterface
public interface Rule extends Port {}
",
            ),
            (
                "src/a/C.kt",
                r"package a
class C : Rule {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "an expect type implemented in Java",
        min: 1,
        files: &[
            (
                "src/a/Port.kt",
                r"package a
expect interface Port {
    fun x()
}
",
            ),
            (
                "src/jvm/Port.kt",
                r"package a
actual interface Port {
    actual fun x()
}
",
            ),
            (
                "src/jvm/C.java",
                r"package a;
public class C implements Port { public void x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "one implementer per language",
        min: 2,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/a/C.kt",
                r"package a
class C : Port {
    override fun x() {}
}
",
            ),
            (
                "src/a/D.java",
                r"package a;
public class D implements Port { public void x() {} }
",
            ),
            (
                "src/a/Other.kt",
                r"package a
interface Other
",
            ),
            (
                "src/a/E.java",
                r"package a;
public class E implements Other {}
",
            ),
        ],
        reported: &["a.Other"],
    },
];
