//! Cycles through imports that are gone at run time, with and without
//! `skip_type_imports` of `no_package_cycles`.

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

const REPORT: &str = "rules: {no_package_cycles: true}\n";
const SKIP: &str = "rules: {no_package_cycles: {skip_type_imports: true}}\n";

fn has_cycle(config: &str, files: &[(&str, &str)]) -> bool {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let frontends: Vec<Box<dyn LanguageFrontend>> = vec![
        Box::new(lang_python::PythonFrontend),
        Box::new(lang_typescript::TypeScriptFrontend),
    ];
    let options = CheckOptions {
        project_root: dir.path().to_path_buf(),
        config_path: None,
        format: OutputFormat::Text,
        scip_indexes: Vec::new(),
    };
    let report = CheckFacade::new(frontends).check(&options).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    !report.findings.is_empty()
}

/// Whether the import in `source` closes a cycle by default and with the option.
fn typescript(source: &str) -> (bool, bool) {
    let back = ("src/b/b.ts", "import { a } from '../a/a';\n");
    let files = [("src/a/a.ts", source), back];
    (has_cycle(REPORT, &files), has_cycle(SKIP, &files))
}

fn python(source: &str) -> (bool, bool) {
    let back = ("b/b.py", "import a.a\n");
    let files = [("a/a.py", source), back];
    (has_cycle(REPORT, &files), has_cycle(SKIP, &files))
}

#[test]
fn typescript_type_imports_are_reported_unless_skipped() {
    for source in [
        "import type { B } from '../b/b';\n",
        "import type B from '../b/b';\n",
        "import type * as b from '../b/b';\n",
        "import type B = require('../b/b');\n",
        "import { type B } from '../b/b';\n",
        "import { type B, /* why */ type C as D } from '../b/b';\n",
        "export type { B } from '../b/b';\n",
        "export { type B } from '../b/b';\n",
    ] {
        assert_eq!(typescript(source), (true, false), "{source}");
    }
}

#[test]
fn typescript_imports_with_a_value_always_count() {
    for source in [
        "import { B } from '../b/b';\n",
        "import { type B, c } from '../b/b';\n",
        "import b, { type B } from '../b/b';\n",
        "import type from '../b/b';\n",
        "import { type } from '../b/b';\n",
        "import '../b/b';\n",
        "import {} from '../b/b';\n",
        "export * from '../b/b';\n",
        "export { c, type B } from '../b/b';\n",
        "const b = await import('../b/b');\n",
        "import type { B } from '../b/b';\nimport { c } from '../b/b';\n",
    ] {
        assert_eq!(typescript(source), (true, true), "{source}");
    }
}

#[test]
fn python_type_checking_imports_are_reported_unless_skipped() {
    for source in [
        "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    import b.b\n",
        "from typing import TYPE_CHECKING as TC\nif TC:\n    from b import b\n",
        "import typing as t\nif t.TYPE_CHECKING:\n    import b.b\n",
        "if (TYPE_CHECKING and x):\n    import b.b\n",
        "if x:\n    pass\nelif TYPE_CHECKING:\n    import b.b\n",
        "if not TYPE_CHECKING:\n    pass\nelse:\n    import b.b\n",
        "if x or not TYPE_CHECKING:\n    pass\nelif y:\n    import b.b\n",
        "if TYPE_CHECKING:\n    try:\n        import b.b\n    except ImportError:\n        pass\n",
    ] {
        assert_eq!(python(source), (true, false), "{source}");
    }
}

#[test]
fn python_imports_that_run_always_count() {
    for source in [
        "import b.b\n",
        // A late import still runs.
        "def load():\n    import b.b\n",
        "if TYPE_CHECKING:\n    pass\nelse:\n    import b.b\n",
        "if TYPE_CHECKING:\n    pass\nelif x:\n    import b.b\n",
        "if TYPE_CHECKING or x:\n    import b.b\n",
        "if not TYPE_CHECKING:\n    import b.b\n",
        "if DEBUG:\n    import b.b\n",
        "if TYPE_CHECKING:\n    import b.b\nimport b.b\n",
    ] {
        assert_eq!(python(source), (true, true), "{source}");
    }
}

#[test]
fn the_package_with_the_import_decides() {
    let files = [
        (
            "a/a.py",
            "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    import b.b\n",
        ),
        ("b/b.py", "import a.a\n"),
    ];
    let only = |path: &str| {
        format!(
            "{REPORT}overrides:\n  - paths: [{path}]\n    rules: {{no_package_cycles: {{skip_type_imports: true}}}}\n"
        )
    };
    assert!(!has_cycle(&only("a"), &files));
    assert!(has_cycle(&only("b"), &files));
}
