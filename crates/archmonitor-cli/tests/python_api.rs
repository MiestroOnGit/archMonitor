use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn check(source: &str, exports: &str, status: i32) -> Value {
    let dir = TempDir::new().unwrap();
    for (path, contents) in [
        (
            "archmonitor.yaml",
            "severity: error\nrules: {no_private_python_imports: true}",
        ),
        ("client/main.py", source),
        ("shop/__init__.py", exports),
        ("shop/__main__.py", ""),
        ("shop/types.py", "class Item: pass\nclass Hidden: pass"),
        ("shop/_store.py", "import shop._backend.sql"),
        ("shop/_backend/sql.py", "from shop._store import write"),
        ("shop/orders.py", "from shop.types import Hidden"),
        ("test/check.py", "from shop._store import write"),
    ] {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .assert()
        .code(status);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

#[test]
fn private_modules_belong_to_the_parent_package() {
    let report = check(
        "import shop._store\nimport shop._backend.sql\nimport shop.__main__",
        "",
        1,
    );
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["line"], 1);
    assert_eq!(findings[1]["line"], 2);
    check("import shop.__main__", "", 0);
}

#[test]
fn static_names_override_re_exports_and_dynamic_exports_stay_open() {
    let exports = "from .types import Item as Product, Hidden\n__all__ = ('Product',)";
    let report = check("from shop import Hidden as H", exports, 1);
    assert!(report["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("Hidden"));
    check("from shop import Product", exports, 0);
    check(
        "from shop.types import Hidden",
        "from .types import Item",
        1,
    );
    check("from shop.types import Item", "from .types import Item", 0);
    check(
        "from shop import Hidden",
        "__all__ = []\n__all__.append('Hidden')",
        0,
    );
}
