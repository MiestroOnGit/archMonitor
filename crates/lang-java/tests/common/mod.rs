use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile};
use lang_java::JavaFrontend;
use std::path::PathBuf;

pub fn source(relative: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(relative),
        relative_path: PathBuf::from(relative),
        language: LanguageId::java(),
        contents: contents.to_string(),
    }
}

pub fn extract(files: Vec<SourceFile>) -> archmonitor_plugin_api::LanguageFacts {
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("src")],
        files: files.clone(),
        with_tests: false,
    };
    JavaFrontend.extract(&cx, &files).expect("extract")
}
