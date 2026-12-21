use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, TypeFact, TypeKind,
};
use lang_kotlin::KotlinFrontend;
use std::path::PathBuf;

fn source(path: &str, contents: &str) -> SourceFile {
    let language = if path.ends_with(".java") {
        LanguageId::java()
    } else {
        LanguageId::kotlin()
    };
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language,
        contents: contents.to_string(),
    }
}

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    let all: Vec<SourceFile> = files
        .iter()
        .map(|(path, text)| source(path, text))
        .collect();
    let kotlin: Vec<SourceFile> = all
        .iter()
        .filter(|file| file.language == LanguageId::kotlin())
        .cloned()
        .collect();
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: Vec::new(),
        files: all,
    };
    KotlinFrontend.extract(&cx, &kotlin).unwrap()
}

fn ty<'a>(facts: &'a LanguageFacts, qualified: &str) -> &'a TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.qualified_name == qualified)
        .unwrap_or_else(|| panic!("missing {qualified} in {:?}", facts.types))
}

#[test]
fn nesting_follows_inner_and_companion() {
    let facts = extract(&[(
        "src/a/A.kt",
        "package a\n\nclass A {\n    class Static\n    inner class Inner\n    enum class Kind { X }\n    companion object {\n        class Deep\n    }\n    fun f() {\n        class Local\n    }\n}\n",
    )]);
    let flags = |name: &str| {
        let ty = ty(&facts, name);
        (ty.is_nested, ty.is_static_nested, ty.nested_in_function)
    };
    assert_eq!(flags("a.A"), (false, false, false));
    assert_eq!(flags("a.A.Static"), (true, true, false));
    assert_eq!(flags("a.A.Inner"), (true, false, false));
    assert_eq!(flags("a.A.Deep"), (true, true, false));
    assert_eq!(flags("a.A.Local"), (true, false, true));
    assert_eq!(ty(&facts, "a.A.Kind").kind, TypeKind::Enum);
    assert_eq!(facts.types.len(), 6);
}

#[test]
fn package_paths_follow_files_that_skip_the_common_prefix() {
    let facts = extract(&[(
        "src/store/Table.kt",
        "package com.shop.store\n\nclass Table\n",
    )]);
    let path = |name: &str| {
        let package = facts.packages.iter().find(|item| item.name == name);
        package.unwrap().path.clone()
    };
    assert_eq!(path("com.shop.store"), PathBuf::from("src/store"));
    assert_eq!(path("com.shop"), PathBuf::from("src"));
}
