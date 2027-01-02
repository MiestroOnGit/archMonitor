//! The three-file rootDirs project, with the spans emitted by scip-typescript.
//! The literal points at the re-export. Both type names point through it.

#[path = "rust.rs"]
mod rust;

use super::index::{file, index, relation, token, Document};
use super::{commit, Project, PASSED};
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use serde_json::{json, Value};
use tempfile::TempDir;

const API: &str = "src/api/payment.ts";
const COMMON: &str = "generated/common/index.ts";
const ORDER: &str = "src/orders/stripe.ts";
const REEXPORT: &str =
    "export {Payment as Payable, Options as Settings} from \"../../src/api/payment\";\n";
const PAYMENT: &str = "scip-typescript npm shop 1 src/api/`payment.ts`/Payment#";
const OPTIONS: &str = "scip-typescript npm shop 1 src/api/`payment.ts`/Options#";
const STRIPE: &str = "scip-typescript npm shop 1 src/orders/`stripe.ts`/StripePayment#";
const ENTRY: &str = "scip-typescript npm shop 1 generated/common/`index.ts`/";
const BAN: &str = "forbidden_dependencies: {forbidden: [{from: orders, to: common}]}";

fn project() -> Project {
    let p = Project(TempDir::new().unwrap(), TempDir::new().unwrap());
    p.write(
        "tsconfig.json",
        br#"{"compilerOptions":{"rootDirs":["src","generated"]}}"#,
    );
    p.write(COMMON, REEXPORT.as_bytes());
    p.write(API, b"export interface Payment { charge(): void; }\nexport interface Options { retries: number; }\n");
    p.write(ORDER, b"import { Payable, Settings } from \"../common\";\nclass Logger {}\nexport class StripePayment implements Payable {\n  constructor(logger: Logger, plan: Settings) {}\n  charge() {}\n}\n");
    let method = format!("{STRIPE}charge().");
    let api = Document::new(
        API,
        &[
            token(0, 17, 24, PAYMENT, true),
            token(0, 27, 33, &format!("{PAYMENT}charge()."), true),
            token(1, 17, 24, OPTIONS, true),
        ],
    );
    let mut order = Document::new(
        ORDER,
        &[
            token(0, 34, 45, ENTRY, false),
            token(2, 13, 26, STRIPE, true),
            token(2, 38, 45, PAYMENT, false),
            token(3, 36, 44, OPTIONS, false),
            token(4, 2, 8, &method, true),
        ],
    );
    order.relations.push(relation(STRIPE, PAYMENT));
    order
        .relations
        .push(relation(&method, &format!("{PAYMENT}charge().")));
    let mut common = Document::new(COMMON, &[token(0, 0, 0, ENTRY, true)]);
    common.relations.push(file(ENTRY));
    p.write("index.scip", &index("file:///shop", &[api, order, common]));
    p
}

fn configure(p: &Project, rule: &str, mode: &str) {
    let config = format!("version: 1\nroots: [src, generated]\nseverity: error\nrules:\n  no_unused_code: false\n  {rule}\nscip: {{mode: {mode}}}\n");
    p.write("archmonitor.yaml", config.as_bytes());
}

fn graph(p: &Project, args: &[&str]) -> Value {
    let result = cargo_bin_cmd!("archmonitor")
        .env("XDG_CACHE_HOME", p.1.path())
        .current_dir(p.0.path())
        .arg("graph")
        .args(args)
        .assert()
        .success();
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

#[test]
fn one_implementation_even_with_a_related_method_and_two_indexes() {
    let p = project();
    let rule = "min_interface_implementations: 1";
    configure(&p, rule, "off");
    let repeated = ["--scip", "index.scip", "--scip", "index.scip"];
    p.check(&repeated).code(1).stdout(contains("Payment"));
    assert_eq!(graph(&p, &repeated)["implementations"], json!([]));
    configure(&p, rule, "required");
    p.check(&repeated).success().stdout(contains(PASSED));
    let result = graph(&p, &repeated);
    let pairs = result["implementations"].as_array().unwrap();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0]["contract"], format!("typescript:{API}:Payment:1"));
    assert_eq!(
        pairs[0]["implementor"],
        format!("typescript:{ORDER}:StripePayment:3")
    );
}

#[test]
fn only_an_alias_for_data_drops_out_of_the_constructor() {
    let p = project();
    let rule = "max_injected_dependencies: 1";
    configure(&p, rule, "off");
    p.check(&[]).code(1).stdout(contains("StripePayment"));
    let labels = || graph(&p, &[])["injections"][0]["collaborators"].clone();
    assert_eq!(labels(), json!(["Logger", "Settings"]));
    configure(&p, rule, "auto");
    p.check(&[]).success();
    assert_eq!(labels(), json!(["Logger"]));
    p.write(API, b"export interface Payment { charge(): void; }\nexport interface Options { reset(): void; }\n");
    p.check(&[]).code(1).stdout(contains("StripePayment"));
    assert_eq!(labels(), json!(["Logger", "Settings"]));
}

fn import(p: &Project, name: &str, target: &str, extra: &str) {
    let literal = format!("\"{name}\"");
    p.write(ORDER, format!("import {literal};\n{extra}").as_bytes());
    let mut common = Document::new(target, &[token(0, 0, 0, ENTRY, true)]);
    common.relations.push(file(ENTRY));
    let import = token(0, 7, 7 + literal.len() as u32, ENTRY, false);
    let order = Document::new(ORDER, &[import]);
    p.write("index.scip", &index("file:///shop", &[common, order]));
}

/// Each rule runs alone. It needs the edge even with unused code disabled.
fn dependency(p: &Project, rule: &str, target: &str) -> String {
    configure(p, rule, "off");
    p.check(&[]).success().stdout(contains(PASSED));
    let off = graph(p, &[]);
    assert_eq!(off["unresolved"][0]["from_file"], ORDER);
    configure(p, rule, "auto");
    let on = graph(p, &[]);
    assert_eq!(on["unresolved"], json!([]));
    let first = on["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["from_file"] == ORDER && edge["line"] == 1)
        .unwrap();
    assert_eq!(first["to_file"], target);
    let check = p
        .check(&[])
        .code(1)
        .stdout(contains(rule.split_once(':').unwrap().0));
    String::from_utf8(check.get_output().stdout.clone()).unwrap()
}

#[test]
fn a_ban_follows_the_reexport_only_when_indirect() {
    let p = project();
    let message = dependency(&p, BAN, COMMON);
    assert!(message.contains("src/orders/stripe.ts:1"));
    let ban = |target: &str| {
        configure(
            &p,
            &format!("forbidden_dependencies: {{forbidden: [{{from: orders, {target}}}]}}"),
            "auto",
        )
    };
    ban("to: api");
    p.check(&[]).success();
    ban("to: api, indirect: true");
    p.check(&[])
        .code(1)
        .stdout(contains("src/orders/stripe.ts:1"))
        .stdout(contains("generated/common/index.ts:1"));
    import(&p, "../common", COMMON, "import \"tax\";\n");
    ban("external: tax");
    p.check(&[])
        .code(1)
        .stdout(contains("src/orders/stripe.ts:2"));
}

#[test]
fn an_indexed_dependency_respects_an_ignore_on_the_import() {
    let p = project();
    import(&p, "../common", COMMON, "");
    p.write(
        ORDER,
        b"import \"../common\"; // archmonitor:ignore forbidden_dependencies -- allowed\n",
    );
    configure(&p, BAN, "auto");
    p.check(&["--format", "json"])
        .success()
        .stdout(contains("\"suppressed\": 1"));
}

#[test]
fn only_a_runtime_cycle_remains_when_type_imports_are_skipped() {
    let p = project();
    let back = "import type { StripePayment } from \"../../src/orders/stripe\";\n";
    p.write(COMMON, format!("{REEXPORT}{back}").as_bytes());
    let message = dependency(&p, "no_package_cycles: true", COMMON);
    assert!(message.contains("src/orders/stripe.ts:1"));
    assert!(message.contains("generated/common/index.ts:2"));
    configure(&p, "no_package_cycles: {skip_type_imports: true}", "auto");
    p.check(&[]).success();
}

#[test]
fn two_imports_of_one_package_only_count_once_towards_fan_out() {
    let p = project();
    let second = "import \"../../generated/common\";\n";
    let extra = "import \"../api/payment\";\n";
    import(&p, "../common", COMMON, extra);
    dependency(&p, "max_package_fan_out: 1", COMMON);
    import(&p, "../common", COMMON, second);
    p.check(&[]).success();
}

#[test]
fn the_import_has_to_follow_the_order_of_the_layers() {
    let p = project();
    let rule = "package_dependency_direction: {layers: [common, orders]}";
    let message = dependency(&p, rule, COMMON);
    assert!(message.contains("src/orders/stripe.ts:1"));
    configure(
        &p,
        "package_dependency_direction: {layers: [orders, common]}",
        "auto",
    );
    p.check(&[]).success();
}

#[test]
fn importing_the_private_file_bypasses_the_public_entry() {
    let p = project();
    let private = "generated/common/private.ts";
    p.write(private, b"export const code = 1;\n");
    import(&p, "../common/private", private, "");
    dependency(&p, "no_internal_imports: true", private);
    import(&p, "../common", COMMON, "");
    p.check(&[]).success();
}

#[test]
fn a_mixed_package_is_judged_by_the_target_file() {
    let p = project();
    let test = "generated/common/data.test.ts";
    p.write(test, b"export const mock = 1;\n");
    import(&p, "../common/data.test", test, "");
    dependency(&p, "no_production_depends_on_test: true", test);
    import(&p, "../common", COMMON, "");
    p.check(&[]).success();
}

#[test]
fn comparing_reexports_does_not_assume_the_new_alias_meant_the_same_before() {
    let p = project();
    configure(&p, "max_injected_dependencies: 1", "required");
    p.write(
        COMMON,
        REEXPORT
            .replace("Options as Settings", "Payment as Settings")
            .as_bytes(),
    );
    commit(&p);
    p.write(COMMON, REEXPORT.as_bytes());
    p.check(&[]).success();
    p.check(&["--base", "main"])
        .success()
        .stdout(contains("1 from before this change"));
}

#[test]
fn a_hypothetical_return_edge_closes_the_indexed_cycle() {
    let p = project();
    let ask = || {
        cargo_bin_cmd!("archmonitor")
            .current_dir(p.0.path())
            .env("XDG_CACHE_HOME", p.1.path())
            .args(["allows", COMMON, ORDER, "--scip", "index.scip"])
            .assert()
    };
    configure(&p, "no_package_cycles: true", "off");
    ask().success().stdout(contains("yes:"));
    configure(&p, "no_package_cycles: true", "auto");
    ask().code(1).stdout(contains("no_package_cycles"));
}

#[test]
fn identical_files_can_share_a_module_link_until_the_build_settings_change() {
    let p = project();
    configure(&p, BAN, "required");
    commit(&p);
    let compare = || p.check(&["--base", "main", "--format", "json"]).success();
    compare().stdout(contains("\"known\": 1"));
    p.write("tsconfig.json", b"{}\n");
    compare().stdout(contains("../common"));
    p.check(&[])
        .code(1)
        .stdout(contains("src/orders/stripe.ts:1"));
}

#[test]
fn a_failed_graph_coverage_check_preserves_the_baseline() {
    let p = project();
    configure(&p, BAN, "required");
    let baseline = || {
        cargo_bin_cmd!("archmonitor")
            .current_dir(p.0.path())
            .env("XDG_CACHE_HOME", p.1.path())
            .arg("baseline")
            .assert()
    };
    baseline().success();
    let path = p.0.path().join("archmonitor.baseline.json");
    let before = std::fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&before).contains("forbidden_dependencies"));
    p.write("src/orders/new.ts", b"export const today = 1;\n");
    baseline()
        .code(2)
        .stderr(contains("missing src/orders/new.ts"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_stale_optional_document_cannot_erase_a_fresh_one() {
    let p = project();
    configure(&p, BAN, "auto");
    let stale = Document::new(ORDER, &[token(20, 0, 1, STRIPE, true)]);
    p.write("old.scip", &index("file:///shop", &[stale]));
    for (a, b) in [("old.scip", "index.scip"), ("index.scip", "old.scip")] {
        p.check(&["--scip", a, "--scip", b])
            .code(1)
            .stdout(contains("forbidden_dependencies"))
            .stdout(contains("do not fit 1 of 3 files"));
    }
    configure(&p, BAN, "required");
    p.check(&["--scip", "old.scip", "--scip", "index.scip"])
        .code(2)
        .stderr(contains("stale"));
}

#[test]
fn an_empty_type_declaration_cannot_supply_required_coverage() {
    let p = project();
    configure(&p, BAN, "required");
    for col in [0, 17] {
        let empty = Document::new(API, &[token(0, col, col, PAYMENT, true)]);
        p.write("index.scip", &index("file:///shop", &[empty]));
        p.check(&["--fail-on", "never"])
            .code(2)
            .stderr(contains("cover no source files"));
    }
}

#[test]
fn adding_an_unrelated_file_does_not_hide_a_new_cycle() {
    let p = project();
    configure(&p, "no_package_cycles: true", "auto");
    p.write("generated/common/return.ts", b"export {};\n");
    commit(&p);
    p.write("src/api/unrelated.ts", b"export const x = 1;\n");
    p.write(
        "generated/common/return.ts",
        br#"import "../../src/orders/stripe";"#,
    );
    p.check(&["--base", "main"])
        .code(1)
        .stdout(contains("no_package_cycles"))
        .stdout(contains("src/orders/stripe.ts:1"));
}

#[test]
fn a_partial_occurrence_cannot_rule_out_the_other_overload() {
    let project = super::Project::new(super::RULE);
    let partial = Document::new(
        "src/shop.js",
        &[
            super::definition(0, 13, super::CART_TOTAL),
            super::definition(1, 14, super::ORDER_TOTAL),
            token(2, 29, 30, super::ORDER_TOTAL, false),
        ],
    );
    project.write("index.scip", &index("file:///code", &[partial]));
    project.check(&[]).success().stdout(contains(super::PASSED));
}

#[path = "strict.rs"]
mod strict;

#[test]
fn file_reachability_keeps_an_orphan_when_scip_resolves_a_different_path() {
    let p = project();
    p.write("src/unused.ts", b"export {};\n");
    let rule = "no_unreachable_files: {entry_files: [src/orders/stripe.ts]}";
    for mode in ["off", "auto"] {
        configure(&p, rule, mode);
        p.check(&[])
            .code(1)
            .stdout(contains("src/unused.ts"))
            .stdout(contains("1 error(s)"));
    }
}
