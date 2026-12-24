use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "annotation type (@interface)",
        min: 1,
        files: &[(
            "src/main/java/a/Audited.java",
            r"package a;
import java.lang.annotation.*;
@Retention(RetentionPolicy.SOURCE)
public @interface Audited {}
",
        )],
        reported: &[],
    },
    Case {
        name: "annotation with nested @interface List",
        min: 1,
        files: &[(
            "src/main/java/a/Valid.java",
            r"package a;
public @interface Valid { String value(); @interface List { Valid[] value(); } }
",
        )],
        reported: &[],
    },
    Case {
        name: "@FunctionalInterface used by lambdas",
        min: 1,
        files: &[
            (
                "src/main/java/a/Rule.java",
                r"package a;
@FunctionalInterface
public interface Rule { boolean test(String s); }
",
            ),
            (
                "src/main/java/a/Use.java",
                r"package a;
class Use { Rule r = s -> s.isEmpty(); }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "memberless marker, no implementor (group/view)",
        min: 1,
        files: &[(
            "src/main/java/a/OnCreate.java",
            r"package a;
public interface OnCreate {}
",
        )],
        reported: &["OnCreate"],
    },
    Case {
        name: "ordinary lonely interface",
        min: 1,
        files: &[(
            "src/main/java/a/Port.java",
            r"package a;
public interface Port { void x(); }
",
        )],
        reported: &["Port"],
    },
    Case {
        name: "sealed interface with records",
        min: 1,
        files: &[(
            "src/main/java/a/Shape.java",
            r"package a;
public sealed interface Shape permits Circle {}
record Circle(double r) implements Shape {}
",
        )],
        reported: &[],
    },
    Case {
        name: "anonymous class and enum implementors",
        min: 1,
        files: &[(
            "src/main/java/a/A.java",
            r"package a;
interface P { void x(); }
interface Q { }
enum E implements Q { ONE }
class U { P p = new P() { public void x() {} }; }
",
        )],
        reported: &[],
    },
    Case {
        name: "interface -> abstract -> concrete",
        min: 1,
        files: &[(
            "src/main/java/a/A.java",
            r"package a;
interface P { void x(); }
abstract class B implements P {}
class C extends B { public void x() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "enum constant with body",
        min: 1,
        files: &[(
            "src/main/java/a/Op.java",
            r"package a;
interface Fn { int f(int a); }
enum Op implements Fn { ADD { public int f(int a){return a;} } }
",
        )],
        reported: &[],
    },
    Case {
        name: "qualified FunctionalInterface, abstract annotationless",
        min: 1,
        files: &[(
            "src/main/java/a/A.java",
            r"package a;
@java.lang.FunctionalInterface
interface F { void x(); }
interface G { void x(); }
",
        )],
        reported: &["G"],
    },
    Case {
        name: "contract in two source trees",
        min: 1,
        files: &[
            (
                "src/modA/src/main/java/com/acme/api/Port.java",
                r"package com.acme.api;
public interface Port { void run(); }
",
            ),
            (
                "src/modB/src/main/java/com/acme/api/Port.java",
                r"package com.acme.api;
public interface Port { void run(); }
",
            ),
            (
                "src/modB/src/main/java/com/acme/impl/PortImpl.java",
                r"package com.acme.impl;
import com.acme.api.Port;
public class PortImpl implements Port { public void run() {} }
",
            ),
        ],
        reported: &[],
    },
];
