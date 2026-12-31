//! JVM declaration identities retained until the Java and Kotlin files meet.

use super::JvmPeers;
use crate::{node_text, DataTypes, PlainTypes};
use archmonitor_plugin_api::{EdgeFact, InjectionSite, LanguageFacts, LinkUse, Site, SourceLinks};
use std::collections::HashMap;
use std::path::Path;
use tree_sitter::Node;

impl JvmPeers {
    pub fn present(&self) -> bool {
        !self.packages.is_empty()
    }

    /// Capture only the original tokens in the dotted path. Type arguments
    /// and annotations have independent names and cannot identify the owner.
    pub fn segments(node: Node<'_>, source: &str, file: &Path, path: &str) -> Vec<Site> {
        let mut tokens = Vec::new();
        collect_segments(node, &mut tokens);
        if !tokens
            .iter()
            .map(|token| node_text(*token, source).trim_matches('`'))
            .eq(path.trim_end_matches(".*").split('.'))
        {
            return Vec::new();
        }
        tokens
            .into_iter()
            .map(|token| Site::new(file, token.byte_range()))
            .collect()
    }

    /// Only the written owner may refine an import of an inherited member.
    pub fn record_import(
        &self,
        edge: &EdgeFact,
        sites: &[Site],
        links: Option<&dyn SourceLinks>,
        facts: &mut LanguageFacts,
    ) {
        if edge.raw_target.ends_with(".*") {
            return;
        }
        let Some((package, _)) = self.split(&edge.raw_target) else {
            return;
        };
        let Some(owner) = sites.get(package.split('.').count()) else {
            return;
        };
        if let Some(target) = links.and_then(|links| links.reference(owner, LinkUse::Import, false))
        {
            let key = (edge.from_file.clone(), edge.line, edge.raw_target.clone());
            facts.sites.imports.insert(key, target);
        }
    }

    /// Resolve local collaborators first. The receiving language also decides
    /// whether all other words in a possible peer parameter are plain wrappers.
    pub fn filter_injections(
        &self,
        data: &DataTypes,
        plain: &PlainTypes,
        facts: &mut LanguageFacts,
        links: Option<&dyn SourceLinks>,
        sites: &[Vec<Option<Site>>],
    ) {
        let is_data = data.filter(plain, &facts.types, links);
        let mut positions = HashMap::new();
        for (injection, sites) in facts.injections.iter_mut().zip(sites) {
            let mut sites = sites.iter();
            let mut targets = Vec::new();
            injection.collaborators.retain(|ty| {
                let site = sites.next().and_then(Option::as_ref);
                let reference = links.zip(site);
                let plain_value = plain.holds(ty)
                    && !reference
                        .is_some_and(|(links, site)| plain.has_project_type(ty, site, links));
                let retain = !plain_value && !is_data(ty, site);
                let peer = retain && self.present() && links.is_some();
                targets.extend(peer.then(|| parameter_targets(plain, ty, site?, links?)));
                retain
            });
            injection.collaborator_count = injection.collaborators.len() as u32;
            if targets.is_empty() {
                continue;
            }
            let owner = injection.type_id.clone();
            let position = positions
                .entry((owner.clone(), injection.line))
                .or_insert(0);
            for target in targets {
                let key = (owner.clone(), injection.line, *position);
                facts
                    .sites
                    .parameters
                    .extend(target.map(|sites| (key, sites)));
                *position += 1;
            }
        }
        facts
            .injections
            .retain(|it| it.site != InjectionSite::Field || it.collaborator_count > 0);
    }
}

fn parameter_targets(
    plain: &PlainTypes,
    ty: &str,
    site: &Site,
    links: &dyn SourceLinks,
) -> Option<Vec<Site>> {
    if ty.len() != site.bytes.len() {
        return None;
    }
    let mut targets = Vec::new();
    let can_be_data = plain.holds_data_by(ty, false, |offset, name| {
        let start = site.bytes.start + offset;
        let token = Site::new(&site.file, start..start + name.len());
        targets.push(links.reference(&token, LinkUse::Injection, false)?);
        Some(true)
    });
    can_be_data.then_some(targets)
}

fn collect_segments<'a>(node: Node<'a>, tokens: &mut Vec<Node<'a>>) {
    match node.kind() {
        "identifier" | "type_identifier" => tokens.push(node),
        "user_type"
        | "generic_type"
        | "qualified_identifier"
        | "navigation_expression"
        | "scoped_identifier"
        | "scoped_type_identifier"
        | "field_access" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                collect_segments(child, tokens);
            }
        }
        _ => {}
    }
}
