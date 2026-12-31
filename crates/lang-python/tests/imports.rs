//! Which file an import leads to, with several source roots and at the
//! project root.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, PackageId, SourceFile,
};
use lang_python::PythonFrontend;
use std::path::PathBuf;

fn source(path: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language: LanguageId::python(),
        contents: contents.to_string(),
    }
}

/// Extract with the `roots` of a config. None stands for the project root.
fn extract(roots: &[&str], files: Vec<SourceFile>) -> LanguageFacts {
    let project_root = PathBuf::from("/project");
    let mut roots: Vec<PathBuf> = roots.iter().map(|root| project_root.join(root)).collect();
    if roots.is_empty() {
        roots.push(project_root.clone());
    }
    let cx = ExtractContext {
        project_root,
        roots,
        files: files.clone(),
        with_tests: false,
    };
    PythonFrontend.extract(&cx, &files).expect("extract")
}

/// Each import as `file:line -> target file`, in the order of the imports.
fn imports(facts: &LanguageFacts) -> Vec<String> {
    let edges = facts.edges.iter();
    edges
        .map(|edge| {
            let to = edge.to_file.as_ref().expect("a project file");
            let from = edge.from_file.display();
            format!("{from}:{} -> {}", edge.line, to.display())
        })
        .collect()
}

fn unresolved(facts: &LanguageFacts) -> Vec<String> {
    let imports = facts.unresolved.iter();
    imports
        .map(|import| format!("{}:{}", import.from_file.display(), import.line))
        .collect()
}

#[test]
fn an_absolute_import_finds_the_module_below_another_root() {
    let facts = extract(
        &["src", "tests"],
        vec![
            source("src/pkg/__init__.py", ""),
            source("src/pkg/a.py", "class A:\n    pass\n"),
            source("src/pkg/b.py", "import conftest\n"),
            source("tests/conftest.py", "VALUE = 1\n"),
            source(
                "tests/test_a.py",
                "from pkg.a import A\nimport pkg.a\nfrom pkg import a\n",
            ),
            source("tests/unit/test_deep.py", "from pkg.a import A\n"),
        ],
    );
    assert_eq!(
        imports(&facts),
        [
            "src/pkg/b.py:1 -> tests/conftest.py",
            "tests/test_a.py:1 -> src/pkg/a.py",
            "tests/test_a.py:2 -> src/pkg/a.py",
            "tests/test_a.py:3 -> src/pkg/a.py",
            "tests/unit/test_deep.py:1 -> src/pkg/a.py",
        ]
    );
    assert_eq!(unresolved(&facts), [""; 0]);
}

#[test]
fn a_package_of_one_name_in_two_roots_gives_the_modules_of_both() {
    let facts = extract(
        &["app", "libs"],
        vec![
            source("app/common/__init__.py", ""),
            source("app/common/only_app.py", "class OnlyApp:\n    pass\n"),
            source(
                "app/main.py",
                "from common.only_lib import OnlyLib\nfrom common import only_lib, only_app\n",
            ),
            source("libs/common/__init__.py", ""),
            source("libs/common/only_lib.py", "class OnlyLib:\n    pass\n"),
            source(
                "libs/tools/deep/job.py",
                "from common.only_app import OnlyApp\nimport common.only_lib\n",
            ),
        ],
    );
    assert_eq!(
        imports(&facts),
        [
            "app/main.py:1 -> libs/common/only_lib.py",
            "app/main.py:2 -> libs/common/only_lib.py",
            "app/main.py:2 -> app/common/only_app.py",
            "libs/tools/deep/job.py:1 -> app/common/only_app.py",
            "libs/tools/deep/job.py:2 -> libs/common/only_lib.py",
        ]
    );
    assert_eq!(unresolved(&facts), [""; 0]);
}

/// Two roots hold `common/util.py`, so `common.util` has no single answer. This
/// records the choice: the module below the directory of the importing file,
/// or else the first one by path, also for a file below the other root.
#[test]
fn a_module_in_two_roots_is_the_one_below_the_importing_file_or_the_first() {
    let import = "from common.util import Util\n";
    let facts = extract(
        &["app", "libs"],
        vec![
            source("app/common/util.py", "class Util:\n    pass\n"),
            source("app/web/views.py", import),
            source("libs/common/util.py", "class Util:\n    pass\n"),
            source("libs/tools/deep/job.py", import),
            source("libs/top.py", import),
        ],
    );
    assert_eq!(
        imports(&facts),
        [
            "app/web/views.py:1 -> app/common/util.py",
            "libs/tools/deep/job.py:1 -> app/common/util.py",
            "libs/top.py:1 -> libs/common/util.py",
        ]
    );
}

#[test]
fn a_relative_import_reaches_the_project_root() {
    let facts = extract(
        &[],
        vec![
            source("helper.py", "VALUE = 1\n"),
            source(
                "main.py",
                "from . import helper\nfrom .helper import VALUE\n",
            ),
            source(
                "pkg/a.py",
                "from .. import shared\nfrom .. import helper\nfrom ..helper import VALUE\n\
                 from ..shared import util\nfrom ..shared.util import Util\n",
            ),
            source(
                "pkg/deep/b.py",
                "from ... import helper\nfrom ...shared import util\n",
            ),
            source("shared/__init__.py", ""),
            source("shared/util.py", "class Util:\n    pass\n"),
        ],
    );
    assert_eq!(unresolved(&facts), [""; 0]);
    assert_eq!(
        imports(&facts),
        [
            "main.py:1 -> helper.py",
            "main.py:2 -> helper.py",
            "pkg/a.py:1 -> shared/__init__.py",
            "pkg/a.py:2 -> helper.py",
            "pkg/a.py:3 -> helper.py",
            "pkg/a.py:4 -> shared/util.py",
            "pkg/a.py:5 -> shared/util.py",
            "pkg/deep/b.py:1 -> helper.py",
            "pkg/deep/b.py:2 -> shared/util.py",
        ]
    );
    // The project root is the package `.`, the parent of the others. A module
    // in it has that package, whichever way it is imported.
    let names: Vec<&str> = facts.packages.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, [".", "pkg", "pkg/deep", "shared"]);
    let root = PackageId::new(&LanguageId::python(), ".");
    let to_helper = facts
        .edges
        .iter()
        .filter(|edge| edge.to_file.as_deref() == Some("helper.py".as_ref()));
    assert!(to_helper.into_iter().all(|edge| edge.to_package == root));
}

#[test]
fn a_relative_import_above_the_project_root_stays_unresolved() {
    let facts = extract(
        &[],
        vec![
            source("helper.py", "VALUE = 1\n"),
            source("main.py", "from .. import helper\n"),
            source("pkg/a.py", "from ... import helper\nfrom ...pkg import a\n"),
        ],
    );
    assert_eq!(imports(&facts), [""; 0]);
    assert_eq!(
        unresolved(&facts),
        ["main.py:1", "pkg/a.py:1", "pkg/a.py:2"]
    );
    assert!(facts.unresolved.iter().all(|import| !import.external));
}

#[test]
fn literal_runtime_imports_need_a_stable_callee_and_a_unique_project_module() {
    let code = r#"import importlib
importlib.import_module("cart.pay")
__import__('cart.pay')
if TYPE_CHECKING:
    __import__('cart.pay')
def fake(importlib, __import__):
    importlib.import_module("cart.pay")
    __import__('cart.pay')
importlib.import_module(path)
importlib.import_module(".pay", package="cart")
importlib.import_module(f"cart.pay")
__import__('elsewhere')
__import__('shared')
__import__('sys')
"#;
    let facts = extract(
        &["src", "other"],
        vec![
            source("src/app.py", code),
            source("src/cart/pay.py", ""),
            source("src/shared.py", ""),
            source("other/shared.py", ""),
            source("src/sys.py", ""),
        ],
    );
    assert_eq!(
        imports(&facts),
        [
            "src/app.py:2 -> src/cart/pay.py",
            "src/app.py:3 -> src/cart/pay.py",
            "src/app.py:5 -> src/cart/pay.py",
        ]
    );
    assert!(facts.edges[2].type_only);
    assert_eq!(unresolved(&facts), ["src/app.py:1"]);
}

#[test]
fn local_import_hooks_and_rebindings_do_not_create_runtime_edges() {
    for code in [
        "import importlib\nimportlib = fake\nimportlib.import_module('pay')",
        "import importlib\nimportlib.import_module = fake\nimportlib.import_module('pay')",
        "import importlib as other\nimportlib.import_module('pay')",
        "from custom import __import__\n__import__('pay')",
        "def __import__(name): pass\n__import__('pay')",
        "def load():\n    __import__('pay')\n    __import__ = fake",
        "from custom import *\n__import__('pay')",
        "def patch():\n    global __import__\n    __import__ = fake\npatch()\n__import__('pay')",
        "match hook:\n    case __import__:\n        __import__('pay')",
        "importlib.import_module('pay')",
    ] {
        let facts = extract(
            &["src"],
            vec![source("src/app.py", code), source("src/pay.py", "")],
        );
        assert!(facts.edges.is_empty(), "{code}");
    }
}

#[test]
fn importlib_needs_a_real_binding_in_its_scope() {
    let code = "def load():\n    import importlib\n    importlib.import_module('pay')\nimportlib.import_module('pay')\n__import__('pay')";
    let mut files = vec![source("src/app.py", code), source("src/pay.py", "")];
    assert_eq!(
        imports(&extract(&["src"], files.clone())),
        ["src/app.py:3 -> src/pay.py", "src/app.py:5 -> src/pay.py"]
    );
    files.push(source("src/importlib.py", ""));
    assert_eq!(
        imports(&extract(&["src"], files)),
        [
            "src/app.py:2 -> src/importlib.py",
            "src/app.py:5 -> src/pay.py"
        ]
    );
}
