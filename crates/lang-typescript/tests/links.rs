#[path = "links/aliases.rs"]
mod aliases;

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, Site, SourceFile, SourceLinks,
};
use lang_typescript::TypeScriptFrontend;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Links {
    definitions: HashMap<Site, Site>,
    modules: HashMap<Site, PathBuf>,
    targets: HashMap<Site, Vec<Site>>,
}

impl SourceLinks for Links {
    fn definition(&self, site: &Site) -> Option<Site> {
        assert_original(site);
        self.definitions.get(site).cloned()
    }

    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        assert_original(site);
        self.modules.get(site).cloned()
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        assert_original(site);
        self.targets.get(site).cloned().unwrap_or_default()
    }
}

const PAGE: &str =
    "<p>é</p>\r\n<script context='module'>import './title';</script>\r\n<script lang='ts'>
            import { Port } from './missing';
            class Impl implements Port { constructor(value: Config) {} }
        </script>";
const VIEW: &str = "<template>😀</template><script src='./controller'></script>";

fn assert_original(site: &Site) {
    let text = match site.file.to_str().unwrap() {
        "src/Page.svelte" => PAGE,
        "src/View.vue" => VIEW,
        _ => {
            assert_eq!(site.file.extension().unwrap(), "ts");
            return;
        }
    };
    assert!(
        matches!(
            &text[site.bytes.clone()],
            "'./controller'" | "'./title'" | "'./missing'" | "Port" | "Impl" | "Config"
        ),
        "component offset: {site:?}"
    );
}

fn source(file: &str, contents: &str) -> SourceFile {
    SourceFile {
        relative_path: file.into(),
        path: Path::new("/project").join(file),
        contents: contents.into(),
        language: LanguageId::typescript(),
    }
}

/// The last occurrence, so a use wins over the import that introduces the name.
fn token(file: &SourceFile, name: &str) -> Site {
    let start = file.contents.rfind(name).unwrap();
    Site::new(&file.relative_path, start..start + name.len())
}

fn project(files: Vec<SourceFile>) -> ExtractContext {
    ExtractContext {
        project_root: "/project".into(),
        roots: vec!["src".into(), "generated".into()],
        files,
        with_tests: false,
    }
}

fn indexed(cx: &ExtractContext, links: &Links) -> LanguageFacts {
    TypeScriptFrontend
        .extract_with_links(cx, &cx.files, links)
        .unwrap()
}

#[test]
fn a_barrel_is_the_dependency_but_its_exports_identify_the_types() {
    let api = source(
        "src/api/payment.ts",
        "export interface Payment { charge(): void; }
export interface Options { retries: number; }",
    );
    let common = source(
        "generated/common/index.ts",
        r#"export {Payment as Payable, Options as Settings} from "../../src/api/payment";"#,
    );
    let orders = source(
        "src/orders/stripe.ts",
        r#"import type { Payable, Settings } from "../common";
class Logger {}
export class StripePayment implements Payable {
  constructor(logger: Logger, plan: Settings) {}
  charge() {}
}
import "react";"#,
    );
    let mut links = Links::default();
    links.modules.insert(
        token(&orders, "\"../common\""),
        common.relative_path.clone(),
    );
    links
        .modules
        .insert(token(&orders, "\"react\""), api.relative_path.clone());
    links.modules.insert(
        token(&common, "\"../../src/api/payment\""),
        orders.relative_path.clone(),
    );
    links
        .definitions
        .insert(token(&orders, "Payable"), token(&api, "Payment"));
    links
        .definitions
        .insert(token(&orders, "Settings"), token(&api, "Options"));
    let cx = project(vec![api, common, orders]);
    let original = TypeScriptFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(indexed(&cx, &Links::default()), original);
    assert_eq!(original.unresolved.len(), 2);
    assert!(original.implementations.is_empty());
    assert_eq!(original.injections[0].collaborators, ["Logger", "Settings"]);

    let facts = indexed(&cx, &links);
    assert_eq!(facts.edges.len(), 2);
    let (export, import) = (&facts.edges[0], &facts.edges[1]);
    assert_eq!(export.to_package.as_str(), "typescript:src/api");
    assert_eq!(import.to_package.as_str(), "typescript:generated/common");
    assert_eq!(import.to_file.as_ref().unwrap(), &cx.files[1].relative_path);
    assert_eq!(import.from_file, cx.files[2].relative_path);
    assert_eq!(import.raw_target, "../common");
    assert_eq!(import.line, 1);
    assert!(import.type_only);
    assert_eq!(facts.unresolved.len(), 1);
    assert_eq!(facts.unresolved[0].target, "react");
    assert!(facts.unresolved[0].external);
    assert_eq!(facts.implementations.len(), 1);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    assert_eq!(facts.implementations[0].implementor, facts.types[3].id);
    assert_eq!(facts.injections[0].collaborators, ["Logger"]);
    assert_eq!(facts.injections[0].collaborator_count, 1);
}

#[test]
fn wrapped_data_aliases_and_injected_fields_use_their_own_type_tokens() {
    let api = source(
        "src/data.ts",
        "export type Values = { retries: number };
export class Service {}",
    );
    let orders = source("src/orders.ts", "/* é */ class Client {
    constructor(raw, a: Logger, plan:  Map<string, api.Settings>, b: Logger, attempts = 2, cache?: Values) {}
    @Inject() config: Config;
    state = inject(Token);
}");
    let mut links = Links::default();
    for name in ["Settings", "Config", "Token"] {
        links
            .definitions
            .insert(token(&orders, name), token(&api, "Values"));
    }
    links
        .definitions
        .insert(token(&orders, "Values"), token(&api, "Service"));
    links
        .definitions
        .insert(token(&orders, "raw"), token(&api, "Values"));
    let cx = project(vec![api, orders]);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.injections.len(), 1);
    assert_eq!(
        facts.injections[0].collaborators,
        ["raw", "Logger", "Logger", "Values"]
    );
    assert_eq!(facts.injections[0].collaborator_count, 4);
}

#[test]
fn a_qualified_parent_is_resolved_before_inheriting_methods() {
    let api = source(
        "src/api.ts",
        "export interface Parent<T> { act(): void }
export interface Parent<T> { value: T }",
    );
    let app = source(
        "src/app.ts",
        "interface ParentAlias { value: string }
interface Child extends api.ParentAlias<number> {}
class Client implements Child { value = 1; act() {} }
const x: ParentObject = { value: 1, act() {} };",
    );
    let mut links = Links::default();
    for name in ["ParentAlias", "ParentObject"] {
        links
            .definitions
            .insert(token(&app, name), token(&api, "Parent"));
    }
    let facts = indexed(&project(vec![api, app]), &links);
    assert!(facts.types[0].is_contract);
    assert!(!facts.types[1].is_contract);
    assert!(!facts.types[2].is_contract);
    assert!(facts.types[3].is_contract);
    assert_eq!(facts.implementations.len(), 3);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    assert_eq!(facts.implementations[1].contract, facts.types[3].id);
    assert_eq!(facts.implementations[2].contract, facts.types[0].id);
}

#[test]
fn only_distinct_class_to_type_relationships_fill_missing_parents() {
    let api = source(
        "src/api.ts",
        "export interface First { act(): void }
export interface Second { act(): void }",
    );
    let app = source(
        "src/app.ts",
        "import { First as Exact } from './api';
class Known implements Exact { act() {} }
class Other implements Alias { act() {} }",
    );
    let mut links = Links::default();
    let second = token(&api, "Second");
    links
        .definitions
        .insert(token(&app, "Exact"), second.clone());
    links
        .targets
        .insert(token(&app, "Known"), vec![second.clone()]);
    links.targets.insert(
        token(&app, "Other"),
        vec![
            token(&api, "act"),
            token(&app, "Other"),
            second.clone(),
            second,
        ],
    );
    links
        .targets
        .insert(token(&app, "act"), vec![token(&api, "First")]);
    let facts = indexed(&project(vec![api, app]), &links);
    assert_eq!(facts.implementations.len(), 2);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    assert_eq!(facts.implementations[0].implementor, facts.types[2].id);
    assert_eq!(facts.implementations[1].contract, facts.types[1].id);
    assert_eq!(facts.implementations[1].implementor, facts.types[3].id);
}

#[test]
fn only_original_component_offsets_are_queried() {
    let view = source("src/View.vue", VIEW);
    let page = source("src/Page.svelte", PAGE);
    let api = source(
        "generated/api.ts",
        "export interface Base { run(): void }
export interface Options { n: number }",
    );
    let mut links = Links::default();
    for site in [
        token(&view, "'./controller'"),
        token(&page, "'./title'"),
        token(&page, "'./missing'"),
    ] {
        links.modules.insert(site, api.relative_path.clone());
    }
    links
        .definitions
        .insert(token(&page, "Port"), token(&api, "Base"));
    links
        .definitions
        .insert(token(&page, "Config"), token(&api, "Options"));
    let cx = project(vec![view, page, api]);
    let original = TypeScriptFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(original.unresolved.len(), 3);
    assert_eq!(original.injections[0].collaborator_count, 1);
    assert_eq!(indexed(&cx, &Links::default()), original);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.implementations.len(), 1);
    assert_eq!(facts.injections[0].collaborator_count, 0);
    assert!(facts.unresolved.is_empty());
    let lines: Vec<_> = facts.edges.iter().map(|edge| edge.line).collect();
    assert_eq!(lines, [1, 2, 4]);
}

#[test]
fn a_local_alias_is_not_a_second_export_of_the_same_name() {
    let api = source("src/api.ts", "export interface Payment { charge(): void }");
    let common = source(
        "generated/common/index.ts",
        r#"export {Payment as Payable} from "../../src/api";
export interface Legacy { redeem(): void }"#,
    );
    let app = source(
        "src/app.ts",
        r##"import {Payable as Legacy} from "#common";
class Stripe implements Legacy { charge() {} }"##,
    );
    let mut links = Links::default();
    links
        .modules
        .insert(token(&app, r##""#common""##), common.relative_path.clone());
    links
        .definitions
        .insert(token(&app, "Legacy"), token(&api, "Payment"));
    let facts = indexed(&project(vec![api, common, app]), &links);
    assert_eq!(facts.edges.len(), 2);
    assert!(facts.unresolved.is_empty());
    assert_eq!(facts.implementations.len(), 1);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
}

#[test]
fn a_project_service_can_have_the_name_of_a_plain_type_or_wrapper() {
    let api = source(
        "src/api.ts",
        "export interface InteractiveMap { draw(): void; zoom(): void; }
export class Calendar {}
export interface Options { retries: number }",
    );
    let app = source(
        "src/app.ts",
        r#"import { Map, Date, Options } from "../common";
class Dashboard {
    constructor(primary: Map, backup: Map, raw, attempts = 2) {}
    @Inject() calendar: Date;
    @Inject() maps: ReadonlyArray<Map>;
    @Inject() mixed: Record<Options, Map>;
    shown: Map = inject(View);
    @Inject() plain: ReadonlyArray<string>;
    @Inject() data: ReadonlyArray<Options>;
}"#,
    );
    let mut links = Links::default();
    for (offset, _) in app.contents.match_indices("Map") {
        let site = Site::new(&app.relative_path, offset..offset + 3);
        links
            .definitions
            .insert(site, token(&api, "InteractiveMap"));
    }
    links
        .definitions
        .insert(token(&app, "Date"), token(&api, "Calendar"));
    let cx = project(vec![app, api]);
    let original = TypeScriptFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(original.injections.len(), 1);
    assert_eq!(original.injections[0].collaborators, ["raw"]);
    assert_eq!(indexed(&cx, &Links::default()), original);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.injections[0].collaborators, ["Map", "Map", "raw"]);
    assert_eq!(facts.injections[0].collaborator_count, 3);
    let fields: Vec<_> = facts.injections[1..]
        .iter()
        .flat_map(|field| &field.collaborators)
        .collect();
    assert_eq!(
        fields,
        ["Date", "ReadonlyArray<Map>", "Record<Options, Map>", "View"]
    );
}

#[test]
fn a_type_query_and_a_runtime_import_can_use_the_same_file() {
    let app = source(
        "src/app.ts",
        r#"type Price = import('../common/config.js').Fee;
type Config = typeof import('../common/config.js');
const plain = import(/* split */ `../common/config.js`);
const dynamic = import(`../common/${name}.js`);
const deferred = () => import('../common/config.js');
"#,
    );
    let config = source(
        "common/config.ts",
        "export interface Fee { amount: number }",
    );
    let cx = project(vec![app, config]);
    let facts = indexed(&cx, &Links::default());
    let modes: Vec<_> = facts.edges.iter().map(|e| (e.line, e.type_only)).collect();
    assert_eq!(modes, [(1, true), (2, true), (3, false), (5, false)]);
    assert!(facts.unresolved.is_empty());
}
