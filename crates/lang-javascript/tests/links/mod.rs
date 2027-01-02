use super::*;

struct Modules;

impl SourceLinks for Modules {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        assert_eq!(site.file, Path::new("src/orders.js"));
        match &APP[site.bytes.clone()] {
            "\"./common\"" | "'./common'" | "'#common'" => Some("generated/common/index.js".into()),
            "'./missing'" => Some("other/missing.js".into()),
            "'./unknown'" => None,
            _ => panic!("only unresolved project specifiers need links"),
        }
    }

    fn definition(&self, _: &Site) -> Option<Site> {
        panic!("a named export does not identify a module")
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        Vec::new()
    }
}

const APP: &str = r#"import { run } from "./common";
export { run } from '../generated/common';
const action = require('./common');
import 'react';
import './missing';
import './unknown';
import '#common';
"#;

#[test]
fn only_a_quoted_specifier_with_a_discovered_target_repairs_a_project_import() {
    let root = Path::new("/project");
    let cx = ExtractContext {
        project_root: root.to_path_buf(),
        roots: vec![],
        files: vec![
            source_file(root, "src/orders.js", APP),
            source_file(
                root,
                "generated/common/index.js",
                "export function run() {}",
            ),
        ],
        with_tests: false,
    };
    let facts = JavaScriptFrontend
        .extract_with_links(&cx, &cx.files, &Modules)
        .unwrap();
    let edges: Vec<_> = facts
        .edges
        .iter()
        .map(|e| (e.line, e.raw_target.as_str()))
        .collect();
    assert_eq!(
        edges,
        [
            (1, "./common"),
            (2, "../generated/common"),
            (3, "./common"),
            (7, "#common")
        ]
    );
    assert!(facts
        .edges
        .iter()
        .all(|e| e.to_package.as_str() == "javascript:generated/common"));
    let missing: Vec<_> = facts
        .unresolved
        .iter()
        .map(|u| (u.target.as_str(), u.external))
        .collect();
    assert_eq!(
        missing,
        [("react", true), ("./missing", false), ("./unknown", false)]
    );
}

const SHOP: &str = "import '@shop/app/common';
export {fee} from 'fees';
require('fees/tax');
import('@shop/app/common');
import 'node:fs';
import 'unrelated';
import 'fees/wrong';
import 'react';
import 'fees/vendor';
import(dynamic);
";

struct Shop;
impl SourceLinks for Shop {
    fn definition(&self, _: &Site) -> Option<Site> {
        None
    }
    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        vec![]
    }
    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        panic!("only proven project-local imports need a link")
    }
    fn project_module(&self, site: &Site) -> Option<PathBuf> {
        match &SHOP[site.bytes.clone()] {
            "'@shop/app/common'" | "'fees/wrong'" => Some("pkg/app/common.js".into()),
            "'fees'" | "'fees/tax'" => Some("pkg/fees/index.ts".into()),
            "'fees/vendor'" => Some("pkg/fees/node_modules/x/index.js".into()),
            other => panic!("unexpected request for {other}"),
        }
    }
}

#[test]
fn package_self_imports_and_unique_workspace_members_need_matching_file_owners() {
    let p = TempProject::new();
    p.write(
        "package.json",
        r#"{"workspaces":{"packages":["pkg/*","!pkg/legacy"]}}"#,
    );
    p.write(
        "pkg/app/package.json",
        r#"{"name":"@shop/app","exports":{"./common":"./common.js"}}"#,
    );
    p.write("pkg/fees/package.json", r#"{"name":"fees"}"#);
    p.write("pkg/legacy/package.json", r#"{"name":"unrelated"}"#);
    let file = |path, text| source_file(&p.root, path, text);
    let mut fees = file("pkg/fees/index.ts", "export const fee = 0");
    fees.language = LanguageId::typescript();
    let files = vec![
        file("pkg/app/main.js", SHOP),
        file("pkg/app/common.js", ""),
        fees,
        file("pkg/legacy/index.js", ""),
        file("pkg/fees/node_modules/x/index.js", ""),
    ];
    let mut cx = ExtractContext {
        project_root: p.root.clone(),
        roots: vec![],
        files,
        with_tests: false,
    };
    let check = |cx: &ExtractContext| {
        JavaScriptFrontend
            .extract_with_links(cx, &cx.files[..2], &Shop)
            .unwrap()
    };
    let plain = JavaScriptFrontend.extract(&cx, &cx.files[..2]).unwrap();
    assert_eq!(
        plain.edges.len(),
        2,
        "package exports resolve without an index"
    );
    let facts = check(&cx);
    let destinations: Vec<_> = facts
        .edges
        .iter()
        .map(|e| (e.line, e.to_package.as_str()))
        .collect();
    assert_eq!(
        destinations,
        [
            (1, "javascript:pkg/app"),
            (2, "typescript:pkg/fees"),
            (3, "typescript:pkg/fees"),
            (4, "javascript:pkg/app")
        ]
    );
    assert_eq!(facts.unresolved.len(), 5);
    assert!(facts.unresolved.iter().all(|item| item.external));
    p.write("package.json", "{}");
    assert_eq!(check(&cx).edges.len(), 2);
    p.write("pnpm-workspace.yaml", "packages: ['pkg/*', '!pkg/legacy']");
    assert_eq!(check(&cx).edges.len(), 4);
    p.write("pkg/other/package.json", r#"{"name":"fees"}"#);
    cx.files.push(file("pkg/other/index.js", ""));
    assert_eq!(check(&cx).edges.len(), 2);
}

const PRIVATE: &str = "import '#common';
import '#lib/pay';
import '#external';
import '#lib/external';
import '#mixed';
import '@src/missing';
import 'another';
import 'vendor';
import './data.json';
import '@shop/demo/common';";

struct Private;

impl SourceLinks for Private {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        let name = &PRIVATE[site.bytes.clone()];
        assert!(
            matches!(
                name,
                "'#mixed'" | "'another'" | "'vendor'" | "'./data.json'"
            ),
            "unexpected advisory link for {name}"
        );
        None
    }

    fn project_module(&self, site: &Site) -> Option<PathBuf> {
        match &PRIVATE[site.bytes.clone()] {
            "'#common'" | "'#lib/pay'" | "'@src/missing'" | "'@shop/demo/common'" => {
                Some("generated/common.js".into())
            }
            other => panic!("unexpected required link for {other}"),
        }
    }

    fn definition(&self, _: &Site) -> Option<Site> {
        None
    }
    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        vec![]
    }
}

#[test]
fn private_and_specific_project_aliases_are_required_but_npm_and_assets_are_not() {
    let p = TempProject::new();
    p.write(
        "package.json",
        r##"{
        "name":"@shop/demo",
        "imports":{
            "#common":"./generated/common.js",
            "#lib/*":{"import":"./lib/*.js","default":"./src/*.js"},
            "#external":"another",
            "#lib/external":"another",
            "#mixed":{"node":"another","default":"./src/pay.js"}
        }
    }"##,
    );
    p.write(
        "jsconfig.json",
        r#"{"compilerOptions":{"paths":{
        "*":["./src/*"],
        "vendor":["./node_modules/vendor/index.js"],
        "@src/*":["./src/*"]
    }}}"#,
    );
    let cx = ExtractContext {
        project_root: p.root.clone(),
        roots: vec![],
        with_tests: false,
        files: vec![
            source_file(&p.root, "src/index.js", PRIVATE),
            source_file(&p.root, "generated/common.js", ""),
        ],
    };
    let facts = JavaScriptFrontend
        .extract_with_links(&cx, &cx.files, &Private)
        .unwrap();
    let required = facts
        .edges
        .iter()
        .map(|e| e.raw_target.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        required,
        ["#common", "#lib/pay", "@src/missing", "@shop/demo/common"]
    );
    assert_eq!(facts.unresolved.len(), 6);
}

#[test]
fn a_literal_template_and_private_package_redirects_reach_the_direct_module() {
    let p = TempProject::new();
    p.write(
        "package.json",
        r##"{
        "name":"@shop/demo",
        "imports":{
            "#common":"@shop/demo/common",
            "#shortcut":"#common",
            "#nested/*":"@shop/demo/*",
            "#bad":"node:fs",
            "#cycle":"#cycle"
        }
    }"##,
    );
    const JS: &str = "import(`@shop/demo/common`);
require(/* literal */ `#common`);
import('#shortcut');
import('#nested/common');
import('#bad');
import('#cycle');
import(`@shop/demo/${target}`);";
    struct Redirect;
    impl SourceLinks for Redirect {
        fn module_file(&self, s: &Site) -> Option<PathBuf> {
            assert!(matches!(
                &JS[s.bytes.clone()],
                "`@shop/demo/common`" | "`#common`" | "'#shortcut'" | "'#nested/common'"
            ));
            Some("generated/common.js".into())
        }
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
    }
    let cx = ExtractContext {
        project_root: p.root.clone(),
        roots: vec![],
        with_tests: false,
        files: vec![
            source_file(&p.root, "src/index.js", JS),
            source_file(&p.root, "generated/common.js", ""),
        ],
    };
    let facts = JavaScriptFrontend
        .extract_with_links(&cx, &cx.files, &Redirect)
        .unwrap();
    let edges: Vec<_> = facts.edges.iter().map(|e| e.line).collect();
    assert_eq!(edges, [1, 2, 3, 4]);
    assert_eq!(facts.unresolved.len(), 2);
}
