//! Links to directories, which the search for `Cargo.toml` does not follow.
#![cfg(unix)]

#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile};
use lang_rust::RustFrontend;
use project::{write_crate, TempProject};
use std::os::unix::fs::symlink;
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn links_that_lead_back_up_do_not_stall_the_search_for_manifests() {
    let project = TempProject::new();
    let root = project.root.clone();
    let source = "pub fn f() {}\n";
    write_crate(&root, "one", &[("src/lib.rs", source)]);
    // With one such link, the search ends when a path gets too long. Each
    // further link doubles the number of paths that are that long.
    for dir in ["a", "b", "c"] {
        std::fs::create_dir(root.join(dir)).unwrap();
        symlink("..", root.join(dir).join("up")).unwrap();
    }
    // The checked files come from the caller, which follows no such link.
    let file = SourceFile {
        path: root.join("src/lib.rs"),
        relative_path: "src/lib.rs".into(),
        language: LanguageId::rust(),
        contents: source.to_string(),
    };
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![root],
        files: vec![file.clone()],
        with_tests: false,
    };
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        // Nobody listens anymore once the test has given up.
        let _ = done.send(RustFrontend.extract(&cx, &[file]));
    });
    let facts = result
        .recv_timeout(Duration::from_secs(30))
        .expect("the search for manifests should end")
        .expect("extract rust facts");
    let packages: Vec<_> = facts.packages.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(packages, ["one"]);
}
