//! Import and export bindings say how to find a function. Neither spelling calls it.
use super::{shadowed, EcmaUsage, Place, UsageSyntax};
use crate::{node_text, walk_named, Node};
use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse, Site, SourceFile, SourceLinks};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

pub struct AliasRoutes<'a> {
    files: &'a [SourceFile],
    names: OnceLock<PublicNames>,
}

impl<'a> AliasRoutes<'a> {
    pub fn new(files: &'a [SourceFile]) -> Self {
        Self {
            files,
            names: OnceLock::new(),
        }
    }
}

#[derive(Default)]
struct PublicNames {
    published: HashMap<(PathBuf, String), Option<Published>>,
    consumers: HashMap<String, Vec<Consumer>>,
}

struct Published {
    key: String,
    original: Site,
    alias: Site,
    module: Option<Site>,
}

struct Consumer {
    token: Site,
    alias: Option<Site>,
    module: Option<Site>,
    uses: Vec<Site>,
}

impl EcmaUsage<'_> {
    pub(super) fn indexed_alias(&self, spec: Node<'_>, place: &Place<'_, '_>) -> bool {
        let Some(links) = self.links else {
            return false;
        };
        let Some(name) = spec.child_by_field_name("name") else {
            return false;
        };
        let Some(alias) = spec.child_by_field_name("alias") else {
            return false;
        };
        let file = &place.file.relative_path;
        let original = Site::new(file, name.byte_range());
        let local = Site::new(file, alias.byte_range());
        let direct = links.reference(&original, LinkUse::Alias, false);
        let target = direct.or_else(|| {
            let module = module_site(spec, place.file).and_then(|s| module_file(links, &s));
            let found = module.as_ref().and_then(|file| {
                let key = (file.clone(), node_text(name, place.source).to_string());
                self.public_names().follow(key, links)
            });
            if found.is_none()
                && (module.is_some() || links.reference(&local, LinkUse::Alias, false).is_some())
            {
                links.reference(&original, LinkUse::Alias, true);
            }
            found
        });
        let Some(target) = target else { return false };
        if !agrees(links, &local, &target) {
            return false;
        }
        let text = node_text(alias, place.source);
        if spec.kind() == "export_specifier" {
            return text != "default" && self.public_names().tracked(text, &local, &target, links);
        }
        let Some(root) = place.around.first() else {
            return false;
        };
        references(place.file, place.source, *root, alias)
            .iter()
            .all(|site| agrees(links, site, &target))
    }

    /// Read consumers once only if a public rename needs them. JS and TS may
    /// import each other even when only one language has any exported aliases.
    fn public_names(&self) -> &PublicNames {
        self.routes.names.get_or_init(|| self.read_names())
    }

    fn read_names(&self) -> PublicNames {
        let mut names = PublicNames::default();
        for file in self.routes.files {
            if !matches!(file.language.as_str(), "typescript" | "javascript") {
                continue;
            }
            if !["import", "export", "require"]
                .iter()
                .any(|s| file.contents.contains(s))
            {
                continue;
            }
            if let Some((source, tree)) = self.parse(file) {
                names.read(file, &source, tree.root_node());
            }
        }
        names
    }
}

impl PublicNames {
    fn read(&mut self, file: &SourceFile, source: &str, root: Node<'_>) {
        let site = |n: Node<'_>| Site::new(&file.relative_path, n.byte_range());
        walk_named(root, &mut |node| match node.kind() {
            "import_specifier" | "export_specifier" => {
                let Some(name) = node.child_by_field_name("name") else {
                    return;
                };
                let alias = node.child_by_field_name("alias");
                let is_export = node.kind() == "export_specifier";
                if is_export {
                    let public = alias.unwrap_or(name);
                    let key = (
                        file.relative_path.clone(),
                        node_text(public, source).to_string(),
                    );
                    let binding = Published {
                        key: node_text(name, source).to_string(),
                        original: site(name),
                        alias: site(public),
                        module: module_site(node, file),
                    };
                    self.published
                        .entry(key)
                        .and_modify(|s| *s = None)
                        .or_insert(Some(binding));
                }
                let uses = if is_export {
                    vec![]
                } else {
                    references(file, source, root, alias.unwrap_or(name))
                };
                let import = Consumer {
                    token: site(name),
                    alias: alias.map(site),
                    module: module_site(node, file),
                    uses,
                };
                self.consumers
                    .entry(node_text(name, source).to_string())
                    .or_default()
                    .push(import);
            }
            "property_identifier"
                if node
                    .parent()
                    .is_some_and(|n| n.kind() == "member_expression") =>
            {
                let usage = Consumer {
                    token: site(node),
                    alias: None,
                    module: None,
                    uses: vec![],
                };
                self.consumers
                    .entry(node_text(node, source).to_string())
                    .or_default()
                    .push(usage);
            }
            _ => {}
        })
    }

    /// Some producers emit only a document-local symbol for the incoming
    /// token of a second rename. Follow direct module links back to a binding
    /// with a real declaration and check every public token on the way.
    fn follow(&self, mut key: (PathBuf, String), links: &dyn SourceLinks) -> Option<Site> {
        let mut seen = HashSet::new();
        let mut aliases = Vec::new();
        while seen.insert(key.clone()) {
            let binding = self.published.get(&key)?.as_ref()?;
            aliases.push(&binding.alias);
            if let Some(target) = links.reference(&binding.original, LinkUse::Alias, false) {
                return aliases
                    .into_iter()
                    .all(|alias| agrees(links, alias, &target))
                    .then_some(target);
            }
            let module = module_file(links, binding.module.as_ref()?)?;
            key = (module, binding.key.clone());
        }
        None
    }

    fn tracked(&self, name: &str, exported: &Site, target: &Site, links: &dyn SourceLinks) -> bool {
        self.consumers
            .get(name)
            .into_iter()
            .flatten()
            .all(|c| c.tracked(exported, target, links))
    }
}

impl Consumer {
    fn tracked(&self, exported: &Site, target: &Site, links: &dyn SourceLinks) -> bool {
        let direct = links.reference(&self.token, LinkUse::Alias, false);
        if direct.as_ref() != Some(target) {
            let module = self.module.as_ref().and_then(|m| module_file(links, m));
            if module.as_ref() != Some(&exported.file) {
                return module.is_some() || direct.is_some();
            }
            // A chained rename can lack a declaration for the imported
            // token. Its file and exported binding identify the target.
            if direct.is_some() || self.alias.is_none() {
                return false;
            }
        }
        self.alias
            .iter()
            .chain(&self.uses)
            .all(|site| agrees(links, site, target))
    }
}

fn module_site(spec: Node<'_>, file: &SourceFile) -> Option<Site> {
    let mut parent = spec.parent()?;
    while !matches!(parent.kind(), "import_statement" | "export_statement") {
        parent = parent.parent()?;
    }
    Some(Site::new(
        &file.relative_path,
        parent.child_by_field_name("source")?.byte_range(),
    ))
}

fn module_file(links: &dyn SourceLinks, site: &Site) -> Option<PathBuf> {
    links
        .probe(LinkRequest::new(
            site,
            LinkUse::Alias,
            LinkQuestion::Module,
            false,
        ))
        .module
}

fn agrees(links: &dyn SourceLinks, site: &Site, target: &Site) -> bool {
    let req = LinkRequest::new(site, LinkUse::Alias, LinkQuestion::Definition, true);
    let found = links.probe(req).unique();
    if found.is_some() && found.as_ref() != Some(target) {
        links.finish(req, false);
    }
    found.as_ref() == Some(target)
}

fn references(file: &SourceFile, source: &str, root: Node<'_>, alias: Node<'_>) -> Vec<Site> {
    let text = node_text(alias, source);
    file.contents
        .match_indices(text)
        .filter_map(|(start, _)| {
            let span = start..start + text.len();
            if span == alias.byte_range() {
                return None;
            }
            let site = Site::new(&file.relative_path, span.clone());
            // Preserve unverified template references in component markup.
            if source.get(span.clone()) != Some(text) {
                return Some(site);
            }
            let Some(node) = root.named_descendant_for_byte_range(span.start, span.end) else {
                return Some(site);
            };
            let used = node.byte_range() == span
                && matches!(node.kind(), "identifier" | "shorthand_property_identifier")
                && !shadowed(node, text, source);
            (node.is_error() || used).then_some(site)
        })
        .collect()
}
