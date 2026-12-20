use super::project::{write_crate, write_file};
use std::path::Path;

pub fn write_use_mod_project(root: &Path) {
    write_crate(
        root,
        "demo",
        &[
            (
                "src/lib.rs",
                r#"
mod api;
mod english;
use english::English;
use crate::api::handlers::Handler;
"#,
            ),
            (
                "src/english.rs",
                r#"
use crate::Greeter;
pub struct English;
"#,
            ),
            (
                "src/api/mod.rs",
                r#"
pub mod handlers;
use self::handlers::Handler;
"#,
            ),
            (
                "src/api/handlers.rs",
                r#"
use super::super::english::English;
use crate::api::handlers;
pub struct Handler;
"#,
            ),
        ],
    );
    write_file(
        root,
        "src/lib.rs",
        r#"
mod api;
mod english;
pub trait Greeter {}
use english::English;
use crate::api::handlers::Handler;
"#,
    );
}

pub fn package_names(facts: &archmonitor_plugin_api::LanguageFacts) -> Vec<&str> {
    facts.packages.iter().map(|pkg| pkg.name.as_str()).collect()
}

pub fn edge_debug(facts: &archmonitor_plugin_api::LanguageFacts) -> Vec<(String, String, String)> {
    facts
        .edges
        .iter()
        .map(|edge| {
            (
                edge.from_package.as_str().to_string(),
                edge.to_package.as_str().to_string(),
                edge.raw_target.clone(),
            )
        })
        .collect()
}

pub fn has_edge(
    facts: &archmonitor_plugin_api::LanguageFacts,
    from: &str,
    to: &str,
    raw_contains: Option<&str>,
) -> bool {
    facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == from
            && edge.to_package.as_str() == to
            && raw_matches(&edge.raw_target, raw_contains)
    })
}

fn raw_matches(raw_target: &str, raw_contains: Option<&str>) -> bool {
    raw_contains
        .map(|raw| raw_target.contains(raw) || raw_target == raw)
        .unwrap_or(true)
}
