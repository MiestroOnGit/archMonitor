use super::*;

fn occurrences(file: &SourceFile, name: &str) -> Vec<Site> {
    file.contents
        .match_indices(name)
        .map(|(offset, _)| Site::new(&file.relative_path, offset..offset + name.len()))
        .collect()
}

fn connect(links: &mut Links, app: &SourceFile, name: &str) {
    let mut sites = occurrences(app, name).into_iter();
    let target = sites.next().unwrap();
    for site in sites {
        links.definitions.insert(site, target.clone());
    }
}

#[test]
fn data_fields_and_parents_follow_their_own_aliases() {
    let app = source(
        "src/index.ts",
        r#"
import { Fee as Rate } from "../generated/config.js"
export interface Options { cost: Rate }
export type Alias = Rate;
export interface More extends Rate { retries: number }
export class Service {
  constructor(a: Rate, b: Options, c: Alias, d: More) {}
}"#,
    );
    for (field, expected) in [("amount: number", 0), ("charge(): void", 4)] {
        let api = source(
            "generated/config.ts",
            &format!("export interface Fee {{ {field} }}"),
        );
        let mut links = Links::default();
        for site in occurrences(&app, "Rate") {
            links.definitions.insert(site, token(&api, "Fee"));
        }
        for name in ["Options", "Alias", "More"] {
            connect(&mut links, &app, name);
        }
        let cx = project(vec![app.clone(), api]);
        let original = TypeScriptFrontend.extract(&cx, &cx.files).unwrap();
        assert_eq!(original.injections[0].collaborator_count, 4);
        assert_eq!(indexed(&cx, &Links::default()), original);
        assert_eq!(
            indexed(&cx, &links).injections[0].collaborator_count,
            expected
        );
    }
}

#[test]
fn transparent_aliases_reach_a_contract_for_classes_and_object_literals() {
    let api = source(
        "generated/config.ts",
        "export interface Payment { charge(): void }",
    );
    let app = source(
        "src/index.ts",
        r#"
import { Payment as Contract } from "../generated/config.js"
type Forward = Contract;
type Port = Forward;
type Combined = Contract | string;
type Loop = Loop;
export const service: Port = {charge() {}}
export class Processor implements Port { charge() {} }
export class Other implements Combined {}
export class Last implements Loop {}"#,
    );
    let mut links = Links::default();
    for site in occurrences(&app, "Contract") {
        links.definitions.insert(site, token(&api, "Payment"));
    }
    for name in ["Forward", "Port", "Combined", "Loop"] {
        connect(&mut links, &app, name);
    }
    let rhs = occurrences(&app, "Contract")[1].clone();
    let cx = project(vec![app, api]);
    let facts = indexed(&cx, &links);
    let implementations = &facts.implementations;
    assert_eq!(implementations.len(), 2);
    assert!(implementations
        .iter()
        .all(|edge| edge.contract.as_str().contains("Payment")));
    links.definitions.remove(&rhs);
    assert!(indexed(&cx, &links).implementations.is_empty());
}

#[test]
fn a_rename_alone_is_not_a_use_when_both_names_refer_to_one_declaration() {
    use archmonitor_plugin_api::UseTarget;
    for tail in ["", "billing();", "onClick(billing);"] {
        let api = source("api.ts", "export function pay() {}");
        let app = source(
            "app.ts",
            &format!("import {{ pay as billing }} from './api'; {tail}"),
        );
        let alias = occurrences(&app, "billing");
        let import = token(&app, "pay");
        let mut links = Links::default();
        let files = [api.clone(), app];
        let usage = |links: &Links| {
            let facts = TypeScriptFrontend.usage_with_links(&files, links).unwrap();
            facts
                .uses
                .into_iter()
                .find(|(file, _)| *file == 1)
                .unwrap()
                .1
        };
        let target = token(&api, "pay");
        for site in [&import, &alias[0]] {
            links.definitions.insert(site.clone(), target.clone());
        }
        if let Some(call) = alias.get(1) {
            assert!(usage(&links)
                .iter()
                .any(|usage| usage.start as usize == import.bytes.start
                    && usage.target != UseTarget::Mention));
            links.definitions.insert(call.clone(), target.clone());
        }
        let uses = usage(&links);
        for site in [&import, &alias[0]] {
            assert!(uses
                .iter()
                .any(|name| name.start as usize == site.bytes.start
                    && name.target == UseTarget::Mention));
        }
        if let Some(call) = alias.get(1) {
            assert!(uses
                .iter()
                .any(|name| name.start as usize == call.bytes.start
                    && name.target != UseTarget::Mention));
        }
        links.definitions.remove(&alias[0]);
        assert!(usage(&links)
            .iter()
            .any(|name| name.start as usize == import.bytes.start
                && name.target != UseTarget::Mention));
    }
}

#[test]
fn only_an_unresolved_reference_keeps_a_renamed_import_alive() {
    use archmonitor_plugin_api::UseTarget;
    for (tail, mention) in [
        ("// billing", true),
        ("const text = 'billing'", true),
        ("const pattern = /billing/", true),
        ("const x = obj.billing", true),
        ("function shadow(billing: any) { billing() }", true),
        ("const f = (billing: any) => billing()", true),
        ("{ const billing = 1; log(billing) }", true),
        ("const text = `price: ${billing()}`", false),
        ("const x = {billing}", false),
        (
            "function shadow(billing: any) { billing() } billing()",
            false,
        ),
    ] {
        let api = source("api.ts", "export function pay() {}");
        let app = source(
            "app.ts",
            &format!("import {{ pay as billing }} from './api'; {tail}"),
        );
        let mut links = Links::default();
        let import = token(&app, "pay");
        for site in [import.clone(), occurrences(&app, "billing")[0].clone()] {
            links.definitions.insert(site, token(&api, "pay"));
        }
        let facts = TypeScriptFrontend
            .usage_with_links(&[api, app], &links)
            .unwrap();
        let uses = &facts.uses.iter().find(|(file, _)| *file == 1).unwrap().1;
        let name = uses
            .iter()
            .find(|n| n.start as usize == import.bytes.start)
            .unwrap();
        assert_eq!(name.target == UseTarget::Mention, mention, "{tail}");
    }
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
fn re_exports_require_proof_for_the_public_name_and_relevant_consumers() {
    use archmonitor_plugin_api::UseTarget;
    for (text, tracked, mention) in [
        ("", false, true),
        ("// billing", false, true),
        (
            "import { billing } from './barrel'; billing()",
            false,
            false,
        ),
        ("import { billing } from './barrel'; billing()", true, true),
        (
            "import { billing } from './barrel'; onClick(billing)",
            true,
            true,
        ),
        (
            "import * as api from './barrel'; api.billing()",
            false,
            false,
        ),
        ("import * as api from './barrel'; api.billing()", true, true),
        (
            "import {billing as sale} from './barrel'; sale()",
            false,
            false,
        ),
    ] {
        let api = source("api.ts", "export function pay() {}");
        let barrel = source("barrel.ts", "export { pay as billing } from './api';");
        let mut consumer = source("client.js", text);
        consumer.language = LanguageId::javascript();
        let mut links = Links::default();
        for site in [token(&barrel, "pay"), token(&barrel, "billing")] {
            links.definitions.insert(site, token(&api, "pay"));
        }
        if tracked {
            for site in occurrences(&consumer, "billing") {
                links.definitions.insert(site, token(&api, "pay"));
            }
        }
        let facts = TypeScriptFrontend
            .usage_with_links(&[api, barrel, consumer], &links)
            .unwrap();
        let names = &facts.uses.iter().find(|(i, _)| *i == 1).unwrap().1;
        for start in [9, 16] {
            let found = names
                .iter()
                .any(|name| name.start == start && name.target == UseTarget::Mention);
            assert_eq!(found, mention, "{text} at {start}");
        }
    }
}

#[test]
fn an_unshadowed_use_of_an_imported_alias_must_reach_the_same_declaration() {
    use archmonitor_plugin_api::UseTarget;
    let api = source(
        "api.ts",
        "export function pay() {} export function ship() {}",
    );
    let app = source(
        "app.ts",
        "import { pay as billing } from './api'; billing();",
    );
    let mut links = Links::default();
    for site in [token(&app, "pay"), occurrences(&app, "billing")[0].clone()] {
        links.definitions.insert(site, token(&api, "pay"));
    }
    links
        .definitions
        .insert(token(&app, "billing"), token(&api, "ship"));
    let facts = TypeScriptFrontend
        .usage_with_links(&[api, app], &links)
        .unwrap();
    let uses = &facts.uses.iter().find(|(i, _)| *i == 1).unwrap().1;
    assert!(uses
        .iter()
        .any(|name| name.start == 9 && name.target != UseTarget::Mention));
}

#[test]
fn a_peer_re_export_can_identify_a_rename_with_no_direct_symbol() {
    use archmonitor_plugin_api::UseTarget;
    let api = source("api.ts", "export function pay() {}");
    let mut peer = source("client.js", "export { pay as billing } from './api';");
    peer.language = LanguageId::javascript();
    let app = source("app.ts", "import { billing as charge } from './client.js';");
    let mut links = Links::default();
    for site in [
        token(&peer, "pay"),
        token(&peer, "billing"),
        token(&app, "charge"),
    ] {
        links.definitions.insert(site, token(&api, "pay"));
    }
    let path = token(&app, "'./client.js'");
    let files = [api, peer, app];
    for linked in [false, true] {
        if linked {
            links.modules.insert(path.clone(), "client.js".into());
        }
        let facts = TypeScriptFrontend.usage_with_links(&files, &links).unwrap();
        let names = &facts.uses.iter().find(|(i, _)| *i == 2).unwrap().1;
        assert_eq!(
            names
                .iter()
                .any(|name| name.start == 9 && name.target == UseTarget::Mention),
            linked
        );
    }
}
