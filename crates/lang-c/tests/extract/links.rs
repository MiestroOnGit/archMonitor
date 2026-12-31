use super::source;
use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, Site, SourceLinks};
use lang_c::CFrontend;
use std::path::{Path, PathBuf};

struct Headers(&'static str);

impl SourceLinks for Headers {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        // scip-clang 0.4.3 includes the quotes in its reference to the header.
        assert_eq!(*site, Site::new(Path::new("src/a.c"), 9..19));
        Some(self.0.into())
    }

    fn definition(&self, _: &Site) -> Option<Site> {
        None
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        vec![]
    }
}

#[test]
fn only_an_unresolved_literal_can_use_the_indexed_project_header() {
    let code = "#include \"helper.h\"\n#include \"own.h\"\n#include <string.h>\n#include HEADER\n";
    let files = vec![
        source("src/a.c", code),
        source("src/own.h", ""),
        source("old/helper.h", ""),
    ];
    let mut cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files: files.clone(),
        with_tests: false,
    };
    let mut header = source("api/helper.h", "int act(void);\n");
    header.language = LanguageId::cpp();
    cx.files.push(header);
    assert_eq!(CFrontend.extract(&cx, &files).unwrap().edges.len(), 1);
    let facts = CFrontend
        .extract_with_links(&cx, &files, &Headers("api/helper.h"))
        .unwrap();
    assert_eq!(facts.edges.len(), 2);
    let edge = &facts.edges[0];
    assert_eq!(edge.to_package.as_str(), "cpp:api");
    assert_eq!(edge.to_file.as_deref(), Some(Path::new("api/helper.h")));
    assert_eq!((edge.line, edge.raw_target.as_str()), (1, "helper.h"));
    assert_eq!(facts.unresolved.len(), 2);
    assert!(facts.unresolved[0].external);
    assert_eq!(facts.unresolved[1].target, "HEADER");
}

#[test]
fn a_suffix_match_is_only_a_guess_when_the_build_uses_a_header_map() {
    let files = vec![
        source("src/a.c", "#include \"helper.h\"\n"),
        source("old/helper.h", ""),
        source("api/mapped.h", ""),
    ];
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files,
        with_tests: false,
    };
    let plain = CFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(
        plain.edges[0].to_file.as_deref(),
        Some(Path::new("old/helper.h"))
    );
    let indexed = CFrontend
        .extract_with_links(&cx, &cx.files, &Headers("api/mapped.h"))
        .unwrap();
    assert_eq!(
        indexed.edges[0].to_file.as_deref(),
        Some(Path::new("api/mapped.h"))
    );
}
