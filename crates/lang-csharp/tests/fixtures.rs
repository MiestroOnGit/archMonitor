use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile};
use lang_csharp::CSharpFrontend;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn pass_fixture_extracts() {
    let facts = extract_fixture("pass");
    assert!(facts.diagnostics.is_empty(), "{:?}", facts.diagnostics);
    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "Com.Example.Api"));
    assert!(facts
        .types
        .iter()
        .any(|ty| ty.name == "Greeter" && ty.is_contract));
    assert!(facts.implementations.iter().any(|item| facts
        .types
        .iter()
        .any(|ty| ty.id == item.implementor && ty.name == "HelloGreeter")));
    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.raw_target.contains("Greeter")
            || edge.raw_target.contains("Com.Example.Api")));
}

#[test]
fn fail_fixture_has_architecture_smells() {
    let facts = extract_fixture("fail");
    let wide = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "Com.Example.Wide")
        .expect("wide namespace");
    let child_packages = facts
        .packages
        .iter()
        .filter(|pkg| pkg.parent.as_ref() == Some(&wide.id))
        .count();
    assert!(
        child_packages >= 3,
        "fail fixture should exceed a tight package width, got {child_packages}"
    );

    let lonely = facts
        .types
        .iter()
        .find(|ty| ty.name == "LonelyApi")
        .expect("unimplemented contract");
    assert!(lonely.is_contract);
    assert!(facts
        .implementations
        .iter()
        .all(|item| item.contract != lonely.id));

    let fat = facts
        .injections
        .iter()
        .find(|item| item.collaborator_count >= 6)
        .expect("constructor with many collaborators");
    assert!(fat.collaborator_count >= 6);
}

fn extract_fixture(kind: &str) -> archmonitor_plugin_api::LanguageFacts {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/csharp")
        .join(kind);
    let mut files = Vec::new();
    collect_csharp_files(&root, &root, &mut files);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
        with_tests: false,
    };
    CSharpFrontend
        .extract(&cx, &files)
        .expect("fixture extract")
}

fn collect_csharp_files(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("read {}: {err}", dir.display())) {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_csharp_files(root, &path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("cs") {
            push_csharp_file(root, path, out);
        }
    }
}

fn push_csharp_file(root: &Path, path: PathBuf, out: &mut Vec<SourceFile>) {
    let relative = path.strip_prefix(root).unwrap().to_path_buf();
    out.push(SourceFile {
        path: path.clone(),
        relative_path: relative,
        language: LanguageId::csharp(),
        contents: fs::read_to_string(&path).unwrap(),
    });
}
