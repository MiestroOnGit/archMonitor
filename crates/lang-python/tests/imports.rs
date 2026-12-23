//! Which file an import leads to.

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
