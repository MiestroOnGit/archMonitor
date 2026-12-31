use super::{
    configure, index, project, token, Document, API, BAN, COMMON, ENTRY, ORDER, PAYMENT, STRIPE,
};
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;

#[test]
fn required_coverage_can_succeed_while_a_project_lookup_fails() {
    let p = project();
    configure(&p, BAN, "required");
    p.check(&["--require-scip-links", "--verbose"])
        .code(1)
        .stdout(contains("1 accepted"));
    let order = Document::new(ORDER, &[token(2, 13, 26, STRIPE, true)]);
    let api = Document::new(API, &[token(0, 17, 24, PAYMENT, true)]);
    let mut common = Document::new(COMMON, &[token(0, 0, 0, ENTRY, true)]);
    common.relations.push(super::file(ENTRY));
    p.write("index.scip", &index("file:///shop", &[order, api, common]));
    p.check(&["--verbose"])
        .success()
        .stdout(contains("missing occurrence"));
    p.check(&["--require-scip-links", "--fail-on", "never"])
        .code(2)
        .stderr(contains("src/orders/stripe.ts:1"));
    cargo_bin_cmd!("archmonitor")
        .current_dir(p.0.path())
        .env("XDG_CACHE_HOME", p.1.path())
        .args(["baseline", "--require-scip-links"])
        .assert()
        .code(2);
    assert!(!p.0.path().join("archmonitor.baseline.json").exists());
    configure(&p, BAN, "off");
    use predicates::prelude::PredicateBooleanExt;
    p.check(&["--verbose"])
        .stdout(contains("SCIP current").not());
    p.check(&["--require-scip-links"])
        .code(2)
        .stderr(contains("conflicts"));
}

#[test]
fn an_injected_alias_needs_each_local_link_in_its_chain() {
    const FEE: &str = "scip-typescript npm shop 1 src/api/`payment.ts`/Fee#";
    const ALIAS: &str = "scip-typescript npm shop 1 src/orders/`stripe.ts`/Alias#";
    let p = project();
    configure(&p, "max_injected_dependencies: 1", "auto");
    p.write(API, b"export interface Fee { amount: number }\n");
    p.write(ORDER, b"import { Fee as Rate } from '../api/payment';\nexport type Alias = Rate;\nexport class Service {\n  constructor(a: Alias, b: Alias) {}\n}\n");
    for complete in [true, false] {
        let mut tokens = vec![
            token(1, 12, 17, ALIAS, true),
            token(3, 17, 22, ALIAS, false),
            token(3, 27, 32, ALIAS, false),
        ];
        if complete {
            tokens.push(token(1, 20, 24, FEE, false));
        }
        let order = Document::new(ORDER, &tokens);
        let api = Document::new(API, &[token(0, 17, 20, FEE, true)]);
        let mut common = Document::new(COMMON, &[token(0, 0, 0, ENTRY, true)]);
        common.relations.push(super::file(ENTRY));
        p.write("index.scip", &index("file:///shop", &[order, api, common]));
        let check = p.check(&["--require-scip-links", "--verbose", "--fail-on", "never"]);
        if complete {
            check.success().stdout(contains("3 accepted"));
        } else {
            check.code(2).stderr(contains("src/orders/stripe.ts:2"));
        }
    }
}
