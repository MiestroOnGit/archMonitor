//! Keep the source tokens in exported signatures separate from uses in bodies.
use super::visibility::modifier;
use super::{collect_use_items, line_of, named_children, path_segments, type_site};
use archmonitor_plugin_api::Site;
use extract_common::{node_text, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Signatures {
    pub visible: BTreeSet<String>,
    pub aliases: BTreeMap<String, Vec<Vec<String>>>,
    pub globs: BTreeMap<String, Vec<Vec<String>>>,
    pub uses: Vec<Reference>,
}

pub(crate) struct Reference {
    pub site: Site,
    pub line: u32,
    pub module: String,
    pub owner: Option<String>,
    pub path: Vec<String>,
}

impl Signatures {
    pub(crate) fn record(&mut self, item: Node<'_>, source: &str, module: &str, file: &Path) {
        if item.kind() == "use_declaration" {
            self.imports(item, source, module);
            return;
        }
        let name = item
            .child_by_field_name("name")
            .map(|n| node_text(n, source));
        if let ("type_item", Some(name), Some(ty)) =
            (item.kind(), name, item.child_by_field_name("type"))
        {
            self.aliases
                .entry(format!("{module}::{name}"))
                .or_default()
                .push(path_segments(ty, source));
        }
        let public = modifier(item, source) == "pub";
        if !public && item.kind() != "impl_item" {
            return;
        }
        if let Some(name) = name {
            self.visible.insert(format!("{module}::{name}"));
        }
        let mut scan = Scan {
            module,
            source,
            file,
            uses: &mut self.uses,
            owner: None,
            generics: BTreeSet::new(),
        };
        scan.generics(item);
        match item.kind() {
            "function_item" | "type_item" | "const_item" | "static_item" => scan.signature(item),
            "enum_item" | "trait_item" | "struct_item" | "union_item" => scan.members(item),
            "impl_item" if item.child_by_field_name("trait").is_none() => {
                let Some(ty) = item.child_by_field_name("type") else {
                    return;
                };
                let path = path_segments(ty, source);
                let [name] = path.as_slice() else {
                    return;
                };
                scan.owner = Some(format!("{module}::{name}"));
                scan.members(item);
            }
            _ => (),
        }
    }

    fn imports(&mut self, node: Node<'_>, source: &str, module: &str) {
        let mut imports = vec![];
        collect_use_items(node, source, &[], &mut imports);
        for (item, _) in imports {
            if item.wildcard {
                self.globs
                    .entry(module.to_string())
                    .or_default()
                    .push(item.segments);
            } else if let Some(name) = item.alias.as_ref().or(item.segments.last()) {
                self.aliases
                    .entry(format!("{module}::{name}"))
                    .or_default()
                    .push(item.segments);
            }
        }
    }
}

struct Scan<'a> {
    module: &'a str,
    source: &'a str,
    file: &'a Path,
    uses: &'a mut Vec<Reference>,
    owner: Option<String>,
    generics: BTreeSet<String>,
}

impl Scan<'_> {
    fn members(&mut self, item: Node<'_>) {
        let Some(body) = item.child_by_field_name("body") else {
            return;
        };
        let all = matches!(item.kind(), "enum_item" | "trait_item");
        let mut visible = false;
        let generics = self.generics.clone();
        for child in named_children(body) {
            if child.kind() == "visibility_modifier" {
                visible = node_text(child, self.source) == "pub";
                continue;
            }
            if all || visible || modifier(child, self.source) == "pub" {
                self.generics.clone_from(&generics);
                self.generics(child);
                self.signature(child);
            }
            visible = false;
        }
    }

    fn generics(&mut self, item: Node<'_>) {
        let Some(parameters) = item.child_by_field_name("type_parameters") else {
            return;
        };
        for param in named_children(parameters) {
            if let Some(name) = param.child_by_field_name("name") {
                self.generics
                    .insert(node_text(name, self.source).to_string());
            }
        }
    }

    fn signature(&mut self, node: Node<'_>) {
        match node.kind() {
            "block"
            | "attribute_item"
            | "token_tree"
            | "visibility_modifier"
            | "type_parameter" => return,
            "scoped_type_identifier" | "type_identifier" => {
                self.add(node);
                return;
            }
            _ => (),
        }
        for child in named_children(node) {
            self.signature(child);
        }
    }

    fn add(&mut self, node: Node<'_>) {
        let path = path_segments(node, self.source);
        if path
            .first()
            .is_none_or(|name| name == "Self" || self.generics.contains(name))
        {
            return;
        }
        let Some(site) = type_site(self.file, node) else {
            return;
        };
        self.uses.push(Reference {
            site,
            line: line_of(node),
            module: self.module.to_string(),
            owner: self.owner.clone(),
            path,
        });
    }
}
