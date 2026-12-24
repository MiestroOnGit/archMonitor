//! Kotlin that the grammar reads only after a rewrite, and code that the rewrite
//! used to damage.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// The messages of a check of these Kotlin files. No file may have a syntax
/// error.
fn findings(rules: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = format!("rules: {{{rules}}}\n");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect(&stderr);
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 0, "{diagnostics:#?}");
    let findings = report["findings"].as_array().unwrap().iter();
    let message = |item: &serde_json::Value| item["message"].as_str().unwrap().to_string();
    findings.map(message).collect()
}

#[test]
fn text_outside_ascii_before_an_arrow_is_read() {
    let comment = "package p\n\n/*\nTabelle der Zustände:\n    offen if geprüft\n    größe if maß-> klein\n*/\nclass A {\n    fun f() = 1\n}\n";
    let guard = "package p\n\nclass B(val größe: Boolean) {\n    fun f(x: Any) = when (x) {\n        is Int if größe-> 1\n        else -> 2\n    }\n}\n";
    let files = [("src/p/A.kt", comment), ("src/p/B.kt", guard)];
    let found = findings("max_types_per_package: 1", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("contains 2 type(s)"), "{found:#?}");
}

/// A class that implements `Port` and holds these functions.
fn implementor(functions: &str) -> String {
    format!(
        "package p\n\ninterface Port {{ fun run() }}\n\nclass Guard(val items: List<Int>, val ok: Boolean) : Port {{\n    override fun run() {{}}\n{functions}\n}}\n"
    )
}

#[test]
fn an_if_expression_with_an_arrow_behind_it_keeps_its_class() {
    for function in [
        "    fun ids(): List<Int> {\n        return if (ok) items.map { item -> item + 1 } else emptyList()\n    }",
        "    fun ids(): List<Int> {\n        return if (ok) items.map { item ->\n            item + 1\n        } else emptyList()\n    }",
        "    fun ids(x: Any): List<Int> = when (x) {\n        is String -> if (ok) items.map { item -> item + 1 } else emptyList()\n        else -> emptyList()\n    }",
        "    fun add(): (Int) -> Int {\n        return if (ok) { x -> x + 1 } else { x -> x }\n    }",
        "    fun name(n: Int): String {\n        return if (n > 1) when (n) { 2 -> \"two\"; else -> \"many\" } else \"one\"\n    }",
    ] {
        let files = [("src/p/Guard.kt", &*implementor(function))];
        let found = findings("min_interface_implementations: 1", &files);
        assert_eq!(found, [""; 0], "{function}");
    }
}

#[test]
fn when_guards_are_read() {
    for entry in [
        "is Int if x > 3 -> 1",
        "!is String if ok -> 1",
        "0 if ok -> 1",
        "\"a\" if ok && items.any { item -> item > 1 } -> 1",
        "in items if ok -> 1",
        "else if ok -> 1",
    ] {
        let function = format!(
            "    fun pick(x: Any): Int = when (x) {{\n        {entry}\n        else -> 2\n    }}"
        );
        let files = [("src/p/Guard.kt", &*implementor(&function))];
        let found = findings("min_interface_implementations: 1", &files);
        assert_eq!(found, [""; 0], "{entry}");
    }
}

#[test]
fn a_suspend_type_without_a_blank_is_read() {
    let files = [
        ("src/p/Port.kt", "package p\n\ninterface Port { fun run() }\n"),
        (
            "src/p/A.kt",
            "package p\n\nclass A(val block: suspend() -> Unit, val port: Port) : Port {\n    override fun run() {}\n}\n",
        ),
        (
            "src/p/B.kt",
            "package p\n\nclass B : Port {\n    override fun run() {}\n    fun go(block: suspend(Int) -> Unit) {}\n}\n",
        ),
    ];
    let found = findings("min_interface_implementations: 3", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("has 2 concrete"), "{found:#?}");
}

#[test]
fn comments_behind_rewritten_code_are_read() {
    let rest = "\n// archmonitor:ignore min_interface_implementations -- implemented elsewhere\ninterface Unused {\n    fun x()\n}\n// c1\n// c2\n// c3\n";
    for code in [
        "class A {\n    fun go() { open() }\n    fun open() {}\n}\n",
        "class A {\n    fun f(x: Any) = when (x) {\n        is Int if x > 3 -> 1\n        else -> 2\n    }\n}\n",
        "class A {\n    val f = suspend { 1 }\n}\n",
        "class A {\n    // archmonitor:ignore min_interface_implementations -- elsewhere\n    interface Lock { fun turn() }\n}\n// archmonitor:ignore min_interface_implementations -- elsewhere\ninterface Key { fun turn() }\n",
    ] {
        let source = format!("package p\n\n{code}{rest}");
        let rules = "min_interface_implementations: 1, max_lines_per_file: 1";
        let found = findings(rules, &[("src/p/A.kt", &source)]);
        // The comments are obeyed, and their lines do not count.
        let is_comment = |line: &&str| line.trim_start().starts_with("//");
        let lines = source.lines().count() - source.lines().filter(is_comment).count();
        let expected = format!("file src/p/A.kt has {lines} line(s); maximum is 1");
        assert_eq!(found, [expected], "{code}");
    }
}
