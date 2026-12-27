//! `import()` and `require()` calls, which name a module at run time.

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

const ROUTES: &str = r#"export const routes = [
  { path: '/about', component: () => import(/* webpackChunkName: "about" */ '../views/About') },
  { path: '/home', component: () => import('../views/Home') },
  {
    path: '/old',
    component: () => import(
      // Kept for old links.
      /* webpackPrefetch: true */
      '../views/Old'
    ),
  },
];
const legacy = require(/* not bundled */ '../views/Legacy');
const named = (name: string) => import(/* webpackIgnore: true */ name);
"#;

#[test]
fn a_comment_before_the_module_name_keeps_the_import() {
    let facts = extract(&[
        ("src/router/index.ts", ROUTES),
        ("src/views/About.ts", "export default {};\n"),
        ("src/views/Home.ts", "export default {};\n"),
        ("src/views/Old.ts", "export default {};\n"),
        ("src/views/Legacy.ts", "export default {};\n"),
    ]);
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
    let targets: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| (edge.line, edge.raw_target.as_str()))
        .collect();
    let expected = [
        (2, "../views/About"),
        (3, "../views/Home"),
        (9, "../views/Old"),
        (13, "../views/Legacy"),
    ];
    assert_eq!(targets, expected);
}
