use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile};
use lang_stub::StubFrontend;
use std::path::PathBuf;

#[test]
fn parent_directories_are_packages() {
    let files = vec![source("src/a/b/c/leaf.stub")];
    let facts = StubFrontend
        .extract(&context(&files), &files)
        .expect("extract stub facts");
    let names: Vec<_> = facts
        .packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    assert!(names.contains(&"src/a/b/c"), "packages: {names:?}");
    assert!(names.contains(&"src/a/b"), "packages: {names:?}");
    assert!(names.contains(&"src/a"), "packages: {names:?}");
    assert!(names.contains(&"src"), "packages: {names:?}");
    let leaf = facts
        .packages
        .iter()
        .find(|package| package.name == "src/a/b/c")
        .expect("leaf package");
    assert_eq!(
        leaf.parent.as_ref().map(|id| id.as_str()),
        Some("stub:src/a/b")
    );
}

fn source(relative: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from(relative),
        relative_path: PathBuf::from(relative),
        language: LanguageId::stub(),
        contents: "stub\n".into(),
    }
}

fn context(files: &[SourceFile]) -> ExtractContext {
    ExtractContext {
        project_root: PathBuf::from("."),
        roots: vec![PathBuf::from("src")],
        files: files.to_vec(),
        with_tests: false,
    }
}
