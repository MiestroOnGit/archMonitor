//! Which type a supertype means when either language may declare it.

use super::jvm::{JAVA_PORT, KOTLIN_PORT};
use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "names written in full",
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
                "src/b/C.kt",
                r"package b
class C : a.Port {
    override fun x() {}
}
",
            ),
            (
                "src/b/D.java",
                r"package b;
public class D implements a.Other {}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a Kotlin import wins over the package",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/Port.kt",
                r"package b
interface Port
",
            ),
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
        reported: &["b.Port"],
    },
    Case {
        name: "a Java import wins over the package",
        min: 1,
        files: &[
            ("src/a/Port.kt", KOTLIN_PORT),
            (
                "src/b/Port.java",
                r"package b;
public interface Port {}
",
            ),
            (
                "src/b/C.java",
                r"package b;
import a.Port;
public class C implements Port { public void x() {} }
",
            ),
        ],
        reported: &["b.Port"],
    },
    Case {
        name: "a Java import wins over the package without Kotlin",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/Port.java",
                r"package b;
public interface Port {}
",
            ),
            (
                "src/b/C.java",
                r"package b;
import a.Port;
public class C implements Port { public void x() {} }
",
            ),
        ],
        reported: &["b.Port"],
    },
    Case {
        name: "an import of a library wins over the package",
        min: 1,
        files: &[
            (
                "src/b/Port.java",
                r"package b;
public interface Port {}
",
            ),
            (
                "src/b/C.java",
                r"package b;
import org.lib.Port;
public class C implements Port {}
",
            ),
            (
                "src/c/Port.kt",
                r"package c
interface Port
",
            ),
            (
                "src/c/C.kt",
                r"package c
import org.lib.Port
class C : Port
",
            ),
        ],
        reported: &["b.Port", "c.Port"],
    },
    Case {
        name: "the package wins over a wildcard import",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/Port.kt",
                r"package b
interface Port
",
            ),
            (
                "src/b/C.java",
                r"package b;
import a.*;
public class C implements Port {}
",
            ),
        ],
        reported: &["a.Port"],
    },
    Case {
        name: "a Kotlin alias of a Java interface",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/Names.kt",
                r"package b
import a.Port
typealias Door = Port
",
            ),
            (
                "src/c/C.kt",
                r"package c
import b.Door
class C : Door {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a renamed import",
        min: 1,
        files: &[
            ("src/a/Port.java", JAVA_PORT),
            (
                "src/b/C.kt",
                r"package b
import a.Port as Door
class C : Door {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "nested interfaces",
        min: 1,
        files: &[
            (
                "src/a/Outer.java",
                r"package a;
public class Outer { public interface In { void x(); } }
",
            ),
            (
                "src/a/Shell.kt",
                r"package a
class Shell {
    interface In {
        fun x()
    }
}
",
            ),
            (
                "src/b/C.kt",
                r"package b
import a.Outer
class C : Outer.In {
    override fun x() {}
}
",
            ),
            (
                "src/b/D.java",
                r"package b;
import a.Shell;
public class D implements Shell.In { public void x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "files without a package",
        min: 1,
        files: &[
            (
                "src/Port.java",
                r"public interface Port { void x(); }
",
            ),
            (
                "src/C.kt",
                r"class C : Port {
    override fun x() {}
}
",
            ),
        ],
        reported: &[],
    },
];
