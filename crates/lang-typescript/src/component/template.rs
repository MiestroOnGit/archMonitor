//! Template tags may name globally registered components. Only an index can
//! establish that link. A same-named file is not enough.

use super::{component_kind, raw_length, skipped_length, Kind, Tag};
use crate::pending::ImportBinding;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, LinkUse, PackageId, Site, SourceFile,
    SourceLinks,
};
use extract_common::ecma::{package_name, parent_dir};
use std::collections::HashSet;
use std::path::Path;

pub(crate) fn add_edges(
    cx: &ExtractContext,
    links: &dyn SourceLinks,
    imports: &[ImportBinding],
    facts: &mut LanguageFacts,
) {
    let components: HashSet<_> = cx
        .files
        .iter()
        .filter(|file| component_kind(file).is_some() && file.language == LanguageId::typescript())
        .map(|file| file.relative_path.as_path())
        .collect();
    if components.is_empty() {
        return;
    }
    // A script may import through a facade. Keep the direct edge to it.
    let bound: HashSet<_> = imports
        .iter()
        .map(|binding| (binding.file.as_path(), normalized(&binding.local_name)))
        .collect();
    let mut seen: HashSet<_> = facts
        .edges
        .iter()
        .filter_map(|edge| Some((edge.from_file.clone(), edge.to_file.clone()?)))
        .collect();
    for file in &cx.files {
        let Some(kind) = component_kind(file) else {
            continue;
        };
        visit(&file.contents, kind, |at, name, line| {
            let path = &file.relative_path;
            if bound.contains(&(path.as_path(), normalized(name))) {
                return;
            }
            let site = Site::new(path, at..at + name.len());
            let Some(target) = links.reference(&site, LinkUse::Import, false) else {
                return;
            };
            if &target.file == path || !components.contains(target.file.as_path()) {
                return;
            }
            if seen.insert((path.clone(), target.file.clone())) {
                facts
                    .edges
                    .push(component_edge(file, &target.file, line, name));
            }
        });
    }
}

fn normalized(name: &str) -> String {
    name.replace('-', "").to_ascii_lowercase()
}

fn component_edge(from: &SourceFile, target: &Path, line: u32, name: &str) -> EdgeFact {
    let package = |file| PackageId::new(&from.language, &package_name(&parent_dir(file)));
    EdgeFact {
        from_package: package(&from.relative_path),
        from_file: from.relative_path.clone(),
        to_package: package(target),
        to_file: Some(target.to_owned()),
        line,
        raw_target: name.to_owned(),
        in_test: false,
        type_only: false,
    }
}

fn visit(source: &str, kind: Kind, mut tag_use: impl FnMut(usize, &str, u32)) {
    let mut at = 0;
    let mut line = 1;
    let mut in_template = kind == Kind::Svelte;
    while at < source.len() {
        let rest = &source[at..];
        let length = if let Some(len) = skipped_length(rest, kind) {
            len
        } else if let Some(tag) = Tag::open(rest) {
            if tag.name == "template" {
                in_template = true;
            }
            if in_template
                && (tag.name.starts_with(|c: char| c.is_ascii_uppercase())
                    || tag.name.contains('-'))
            {
                tag_use(at + 1, tag.name, line);
            }
            if !tag.self_closing && matches!(tag.name, "script" | "style") {
                tag.length + raw_length(&rest[tag.length..], tag.name)
            } else {
                tag.length
            }
        } else {
            rest.chars().next().map_or(1, char::len_utf8)
        };
        line += rest[..length].matches('\n').count() as u32;
        at += length;
    }
}
