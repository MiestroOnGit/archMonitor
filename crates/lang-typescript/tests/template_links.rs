use archmonitor_plugin_api::{
    ExtractContext, LanguageFrontend, LanguageId, Site, SourceFile, SourceLinks,
};
use lang_typescript::TypeScriptFrontend;
use std::path::PathBuf;

struct Index(String);
impl SourceLinks for Index {
    fn definition(&self, site: &Site) -> Option<Site> {
        let tag = &self.0[site.bytes.clone()];
        assert!(matches!(tag, "ProductList" | "product-list" | "Missing"));
        (tag != "Missing").then(|| Site::new("ui/List.svelte".as_ref(), 0..1))
    }
    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        None
    }
    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        vec![]
    }
}

#[test]
fn template_tags_only_add_verified_component_edges() {
    let source = |path: &str, code: &str| SourceFile {
        language: LanguageId::typescript(),
        path: PathBuf::from("/project").join(path),
        relative_path: path.into(),
        contents: code.to_owned(),
    };
    for (path, markup) in [
        (
            "App.vue",
            "<template>🍐<!-- <Ignore/> -->\n<product-list/><Missing/></template>",
        ),
        (
            "App.svelte",
            "<script>const x='<Ignore/>';</script>\r\n<ProductList /><ProductList/>",
        ),
    ] {
        let cx = ExtractContext {
            project_root: "/project".into(),
            roots: vec![],
            with_tests: false,
            files: vec![
                source(path, markup),
                source("ui/List.svelte", "<p>Hello</p>"),
            ],
        };
        let plain = TypeScriptFrontend.extract(&cx, &cx.files).unwrap();
        assert!(plain.edges.is_empty());
        let linked = TypeScriptFrontend
            .extract_with_links(&cx, &cx.files, &Index(markup.to_owned()))
            .unwrap();
        assert_eq!(linked.edges.len(), 1);
        assert_eq!(linked.edges[0].line, 2);
        assert_eq!(linked.edges[0].to_file, Some("ui/List.svelte".into()));
    }
}
