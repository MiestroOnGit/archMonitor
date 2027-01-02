use super::super::index::{definition, index, token, Document};
use super::{Project, TempDir};
use serde_json::Value;

#[test]
fn an_index_can_bind_an_aliased_public_signature_to_its_exact_type() {
    let p = Project(TempDir::new().unwrap(), TempDir::new().unwrap());
    p.write(
        "archmonitor.yaml",
        b"severity: error\nrules: {no_internal_imports: {rust_public_signatures: true}}\n",
    );
    p.write("Cargo.toml", b"[workspace]\nmembers=['api','store']\n");
    p.write(
        "api/Cargo.toml",
        b"[package]\nname='api'\nversion='0.1.0'\n[dependencies]\nstore={path='../store'}\n",
    );
    p.write(
        "store/Cargo.toml",
        b"[package]\nname='store'\nversion='0.1.0'\n",
    );
    p.write(
        "store/src/lib.rs",
        b"pub mod internal;\npub use internal::Row as Record;\n",
    );
    p.write("store/src/internal.rs", b"pub struct Row;\n");
    p.write(
        "api/src/lib.rs",
        b"extern crate store as db;\npub fn save(_:db::Record){}\n",
    );
    p.check(&[]).success();
    let row = "rust-analyzer cargo store 0.1.0 internal/Row#";
    let declaration = Document::new("store/src/internal.rs", &[definition(0, 11, row)]);
    let api = Document::new("api/src/lib.rs", &[token(1, 18, 24, row, false)]);
    p.write("index.scip", &index("file:///sample", &[declaration, api]));
    let check = p
        .check(&["--scip", "index.scip", "--format", "json"])
        .code(1);
    let report: Value = serde_json::from_slice(&check.get_output().stdout).unwrap();
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["file"] == "api/src/lib.rs"
                && item["line"] == 2
                && item["related"][0]["file"] == "store/src/internal.rs"),
        "{report}"
    );
}
