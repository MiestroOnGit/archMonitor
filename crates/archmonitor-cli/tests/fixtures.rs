use assert_cmd::cargo::cargo_bin_cmd;
use std::path::{Path, PathBuf};

fn bin() -> assert_cmd::Command {
    cargo_bin_cmd!("archmonitor")
}

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn check(path: &str) -> (i32, String) {
    let output = bin()
        .current_dir(fixture(path))
        .args(["check", "--format", "text"])
        .output()
        .unwrap();
    (
        output.status.code().unwrap_or(2),
        String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr),
    )
}

#[test]
fn language_pass_fixtures_succeed() {
    for path in [
        "fixtures/java/pass",
        "fixtures/typescript/pass",
        "fixtures/javascript/pass",
        "fixtures/python/pass",
        "fixtures/c/pass",
        "fixtures/cpp/pass",
        "fixtures/rust/pass",
        "fixtures/csharp/pass",
        "fixtures/go/pass",
        "fixtures/kotlin/pass",
        "fixtures/stub/pass",
    ] {
        let (code, output) = check(path);
        assert_eq!(code, 0, "{path} should pass:\n{output}");
        assert!(
            output.contains("0 error(s), 0 warning(s)"),
            "{path} produced findings:\n{output}"
        );
    }
}

#[test]
fn language_fail_fixtures_report_violations() {
    for path in [
        "fixtures/java/fail",
        "fixtures/typescript/fail",
        "fixtures/javascript/fail",
        "fixtures/python/fail",
        "fixtures/c/fail",
        "fixtures/cpp/fail",
        "fixtures/rust/fail",
        "fixtures/csharp/fail",
        "fixtures/go/fail",
        "fixtures/kotlin/fail",
        "fixtures/stub/fail",
    ] {
        let (code, output) = check(path);
        assert_eq!(code, 1, "{path} should fail:\n{output}");
        assert!(
            output.contains("error "),
            "{path} did not emit an error finding:\n{output}"
        );
    }
}

#[test]
fn polyglot_fixture_applies_language_width_overrides() {
    let (code, output) = check("fixtures/polyglot");
    assert_eq!(
        code, 1,
        "polyglot fixture should fail Java width:\n{output}"
    );
    assert!(
        output.contains("max_package_width") && output.contains("com.example.wide"),
        "expected Java width violation:\n{output}"
    );
    assert!(
        !output.contains("typescript") && !output.contains("frontend"),
        "TypeScript width 15 should pass:\n{output}"
    );
}
