use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile,
};
use lang_typescript::TypeScriptFrontend;
use std::path::{Path, PathBuf};

fn extract(files: &[(&str, &str)]) -> LanguageFacts {
    let sources: Vec<SourceFile> = files
        .iter()
        .map(|(path, contents)| SourceFile {
            path: Path::new("/project").join(path),
            relative_path: PathBuf::from(path),
            language: LanguageId::typescript(),
            contents: contents.to_string(),
        })
        .collect();
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: Vec::new(),
        files: sources.clone(),
        with_tests: false,
    };
    TypeScriptFrontend.extract(&cx, &sources).unwrap()
}

#[test]
fn components_and_module_variants_are_read() {
    let facts = extract(&[
        (
            "src/ui/App.vue",
            "<template><Table/></template>\n<script setup lang=\"ts\">\nimport Table from '../store/Table.svelte';\nimport { load } from '../store/load.mjs';\nfunction go() { return 1; }\n</script>\n",
        ),
        (
            "src/store/Table.svelte",
            "<script lang=\"ts\">\nimport x from './legacy.cjs';\n</script>\n<p>{x}</p>\n",
        ),
        ("src/store/load.mts", "export const load = 1;\n"),
        ("src/store/legacy.cts", "export default 1;\n"),
    ]);
    assert!(facts.diagnostics.is_empty(), "{:?}", facts.diagnostics);
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
    let targets: Vec<_> = facts
        .edges
        .iter()
        .filter(|edge| edge.from_file == Path::new("src/ui/App.vue"))
        .map(|edge| (edge.line, edge.to_file.clone().unwrap()))
        .collect();
    assert_eq!(
        targets,
        [
            (3, PathBuf::from("src/store/Table.svelte")),
            (4, PathBuf::from("src/store/load.mts")),
        ]
    );
    let go = facts
        .functions
        .iter()
        .find(|item| item.name == "go")
        .unwrap();
    assert_eq!(go.line, 5);
}
