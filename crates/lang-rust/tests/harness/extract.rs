use archmonitor_plugin_api::{
    slash_path, ExtractContext, LanguageFrontend, LanguageId, SourceFile,
};
use lang_rust::RustFrontend;
use std::fs;
use std::path::{Path, PathBuf};

pub fn extract_root(root: &Path) -> archmonitor_plugin_api::LanguageFacts {
    let (cx, files) = load_project(root);
    RustFrontend
        .extract(&cx, &files)
        .expect("extract rust facts")
}

pub fn load_project(root: &Path) -> (ExtractContext, Vec<SourceFile>) {
    let mut files = Vec::new();
    walk_rs(root, root, &mut files);
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let cx = ExtractContext {
        project_root: root.to_path_buf(),
        roots: vec![root.to_path_buf()],
        files: files.clone(),
        with_tests: false,
    };
    (cx, files)
}

fn walk_rs(root: &Path, dir: &Path, files: &mut Vec<SourceFile>) {
    let entries = fs::read_dir(dir).expect("read dir");
    for entry in entries.flatten() {
        visit_rs_entry(root, entry.path(), files);
    }
}

fn visit_rs_entry(root: &Path, path: PathBuf, files: &mut Vec<SourceFile>) {
    if path.is_dir() {
        visit_rs_dir(root, &path, files);
        return;
    }
    if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
        return;
    }
    files.push(source_file(root, path));
}

fn visit_rs_dir(root: &Path, path: &Path, files: &mut Vec<SourceFile>) {
    if path.file_name().is_some_and(|name| name == "target") {
        return;
    }
    walk_rs(root, path, files);
}

fn source_file(root: &Path, path: PathBuf) -> SourceFile {
    let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
    SourceFile {
        path: path.clone(),
        relative_path: PathBuf::from(slash_path(&relative)),
        language: LanguageId::rust(),
        contents: fs::read_to_string(&path).expect("read source"),
    }
}
