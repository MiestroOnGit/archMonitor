use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn check(rules: &str, files: &[(&str, &str)], code: i32) -> Value {
    let dir = TempDir::new().unwrap();
    let config = format!("severity: error\nrules:\n  {rules}\n");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let out = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .assert()
        .code(code);
    if code == 2 {
        return Value::Null;
    }
    serde_json::from_slice(&out.get_output().stdout).unwrap()
}

#[test]
fn files_in_the_same_package_can_form_a_cycle() {
    for (a, b) in [
        (("p/a.ts", "import './b'"), ("p/b.ts", "import './a'")),
        (("p/a.ts", "import './b.js'"), ("p/b.js", "import './a'")),
        (("p/a.py", "from . import b"), ("p/b.py", "from . import a")),
        (
            ("p/a.h", "#include \"b.h\"\n"),
            ("p/b.h", "#include \"a.h\"\n"),
        ),
        (
            ("p/a.hpp", "#include \"b.hpp\"\n"),
            ("p/b.hpp", "#include \"a.hpp\"\n"),
        ),
    ] {
        let rules = "no_package_cycles: true\n  no_file_cycles: true";
        let report = check(rules, &[a, b], 1);
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0]["rule_id"], "no_file_cycles");
        assert_eq!(findings[0]["related"].as_array().unwrap().len(), 2);
        check(rules, &[a, (b.0, "")], 0);
    }
}

#[test]
fn ignored_or_erased_imports_do_not_hide_another_route() {
    let a = ("a.ts", "import './b';\nimport './c';");
    let b = (
        "b.ts",
        "// archmonitor:ignore no_file_cycles -- legacy\nimport './a';",
    );
    let c = ("c.ts", "import type { A } from './a';");
    let report = check("no_file_cycles: true", &[a, b, c], 1);
    assert!(report["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("a.ts -> c.ts -> a.ts"));
    check("no_file_cycles: {skip_type_imports: true}", &[a, b, c], 0);
}

#[test]
fn type_cycles_follow_declared_owners_across_jvm_languages_and_inside_a_csharp_file() {
    for (a, b) in [
        (
            ("A.java", "package p;\nclass A { B b; }"),
            ("B.kt", "package p\nclass B(val a: A)"),
        ),
        (
            ("A.java", "package p;\nclass A { B b; }"),
            ("B.java", "package p; class B { A a; }"),
        ),
        (
            ("A.kt", "package p\nclass A(val b: B)"),
            (
                "B.kt",
                "package p\ntypealias Owner = A\nclass B(val a: Owner)",
            ),
        ),
        (
            ("A.cs", "namespace p;\npartial class A { B b; }"),
            ("B.cs", "namespace p; partial class A {} class B { A? a; }"),
        ),
    ] {
        let rules = "no_package_cycles: true\n  no_type_cycles: {skip_type_imports: true}";
        let report = check(rules, &[a, b], 1);
        let items = report["findings"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["rule_id"], "no_type_cycles");
        assert_eq!(items[0]["related"].as_array().unwrap().len(), 2);
        assert!(
            items[0]["message"]
                .as_str()
                .unwrap()
                .contains("p.A -> p.B -> p.A"),
            "{report}"
        );
        check(rules, &[a, (b.0, "")], 0);
    }
}

#[test]
fn type_cycles_use_one_shortest_chain_and_preserve_other_routes_on_suppression() {
    let a = ("A.cs", "namespace p;\nclass A { B b; C c; }");
    let b = ("B.cs", "namespace p; class B { C c; }");
    let c = ("C.cs", "namespace p; class C { A a; }");
    let rules = "no_type_cycles: true";
    let report = check(rules, &[a, b, c], 1);
    assert_eq!(
        report["findings"][0]["message"],
        "type cycle: p.A -> p.C -> p.A"
    );
    assert_eq!(report["findings"][0]["line"], 2);
    let suppressed = (
        "A.cs",
        "namespace p; class A { B b;\n// archmonitor:ignore no_type_cycles -- temporary\nC c;\n}",
    );
    let report = check(rules, &[suppressed, b, c], 1);
    assert_eq!(
        report["findings"][0]["message"],
        "type cycle: p.A -> p.B -> p.C -> p.A"
    );
}

#[test]
fn type_cycles_require_production_uses_and_unambiguous_targets() {
    let a = ("A.java", "package p; class A { B b; }");
    let b = ("B.java", "package p; class B { A a; }");
    let rules = "no_type_cycles: true";
    check(rules, &[a, ("src/test/java/B.java", b.1)], 0);
    check(
        rules,
        &[a, ("B.java", "package p; import p.A; class B { B b; }")],
        0,
    );
    check(rules, &[a, ("B.java", "package p; class B<A> { A a; }")], 0);
    check("no_type_cycles: {exclude: [B.java]}", &[a, b], 0);
    let report = check(rules, &[a, b, ("other/B.java", "package p; class B {}")], 0);
    assert!(
        report.to_string().contains("ambiguous type reference"),
        "{report}"
    );
}

#[test]
fn base_classes_may_not_use_direct_or_indirect_descendants() {
    let rule = "no_base_uses_derived: true";
    let classes = (
        "Types.cs",
        "namespace Demo;\nclass Middle : Base {}\nclass Leaf : Middle { public static int Count; }",
    );
    let base = ("Base.cs","namespace Demo;\nabstract class Base {\nMiddle Make() => new Middle();\nint Size() => Leaf.Count;\n}");
    let report = check(rule, &[base, classes], 1);
    let items = report["findings"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{report}");
    assert_eq!(items[0]["rule_id"], "no_base_uses_derived");
    assert_eq!(items[0]["file"], "Base.cs");
    assert_eq!(items[0]["line"], 3);
    assert_eq!(items[0]["related"].as_array().unwrap().len(), 1);
    assert_eq!(items[1]["related"].as_array().unwrap().len(), 2);
    check(rule, &[("Base.cs","namespace Demo; abstract class Base { int Size(Box Leaf) => Leaf.Count; } class Box { public int Count; }"),classes],0);
    check(rule, &[("src/test/Base.cs", base.1), classes], 0);
    check(
        "no_base_uses_derived: {exclude: [Base.cs]}",
        &[base, classes],
        0,
    );
    check(
        rule,
        &[(
            "I.cs",
            "interface I { Impl Make(); } class Impl : I { public Impl Make() => this; }",
        )],
        0,
    );
}
