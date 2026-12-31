use crate::syntax::{
    attribute_names, child_of_kind, is_data_type, is_inject_attribute, line_of, named_children,
    PLAIN_TYPES,
};
use archmonitor_plugin_api::{
    InjectionFact, InjectionSite, LanguageFacts, Site, SourceLinks, TypeId,
};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct Injections<'a> {
    pub(crate) type_id: &'a TypeId,
    pub(crate) source: &'a str,
    pub(crate) links: Option<&'a dyn SourceLinks>,
    pub(crate) file: &'a Path,
    pub(crate) facts: &'a mut LanguageFacts,
    pub(crate) sites: &'a mut Vec<Vec<Option<Site>>>,
}

impl Injections<'_> {
    pub(crate) fn collect(&mut self, node: Node<'_>) {
        let is_data = is_data_type(node);
        if let Some(parameters) = child_of_kind(node, "parameter_list").filter(|_| !is_data) {
            self.parameters(node, parameters, InjectionSite::Constructor);
        }
        let members = node.child_by_field_name("body").map(named_children);
        for child in members.unwrap_or_default() {
            if child.kind() == "constructor_declaration" && !is_data {
                self.callable(child, InjectionSite::Constructor);
            } else if has_inject(child, self.source) {
                self.injected_member(child);
            }
        }
    }

    fn injected_member(&mut self, member: Node<'_>) {
        match member.kind() {
            "field_declaration" => {
                if let Some(declaration) = child_of_kind(member, "variable_declaration") {
                    let count = named_children(declaration)
                        .into_iter()
                        .filter(|child| child.kind() == "variable_declarator")
                        .count();
                    self.field(member, declaration, count.max(1));
                }
            }
            "property_declaration" => self.field(member, member, 1),
            "method_declaration" => self.callable(member, InjectionSite::Field),
            _ => {}
        }
    }

    fn callable(&mut self, node: Node<'_>, site: InjectionSite) {
        if let Some(parameters) = node.child_by_field_name("parameters") {
            self.parameters(node, parameters, site);
        }
    }

    fn collaborator(&self, ty: Node<'_>) -> bool {
        let label = node_text(ty, self.source);
        !PLAIN_TYPES.holds(label)
            || self.links.is_some_and(|links| {
                PLAIN_TYPES.has_project_type(label, &Site::new(self.file, ty.byte_range()), links)
            })
    }

    fn parameters(&mut self, node: Node<'_>, parameters: Node<'_>, site: InjectionSite) {
        let types: Vec<_> = named_children(parameters)
            .into_iter()
            .filter(|child| child.kind() == "parameter")
            .filter_map(|parameter| parameter.child_by_field_name("type"))
            .filter(|ty| self.collaborator(*ty))
            .collect();
        if !types.is_empty() || site == InjectionSite::Constructor {
            self.push(site, node, types);
        }
    }

    fn field(&mut self, member: Node<'_>, declaration: Node<'_>, count: usize) {
        let Some(ty) = declaration
            .child_by_field_name("type")
            .filter(|ty| self.collaborator(*ty))
            .filter(|ty| !node_text(*ty, self.source).is_empty())
        else {
            return;
        };
        for _ in 0..count {
            self.push(InjectionSite::Field, member, vec![ty]);
        }
    }

    fn push(&mut self, site: InjectionSite, member: Node<'_>, types: Vec<Node<'_>>) {
        let sites = types
            .iter()
            .map(|ty| Some(Site::new(self.file, ty.byte_range())));
        self.sites.push(sites.collect());
        self.facts.injections.push(InjectionFact {
            type_id: self.type_id.clone(),
            site,
            collaborator_count: types.len() as u32,
            collaborators: types
                .into_iter()
                .map(|ty| node_text(ty, self.source).to_string())
                .collect(),
            file: self.file.to_path_buf(),
            line: line_of(member),
        });
    }
}

fn has_inject(node: Node<'_>, source: &str) -> bool {
    attribute_names(node, source)
        .iter()
        .any(|name| is_inject_attribute(name))
}
