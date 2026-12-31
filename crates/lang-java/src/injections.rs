use crate::lombok::generated_constructors;
use crate::syntax::{is_data_type, is_injected, line_of, named_children, PLAIN_TYPES};
use archmonitor_plugin_api::{
    InjectionFact, InjectionSite, LanguageFacts, Site, SourceLinks, TypeId,
};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct Injections<'a> {
    pub(crate) links: Option<&'a dyn SourceLinks>,
    pub(crate) type_id: &'a TypeId,
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) facts: &'a mut LanguageFacts,
    pub(crate) sites: &'a mut Vec<Vec<Option<Site>>>,
}

impl Injections<'_> {
    pub(crate) fn collect(&mut self, node: Node<'_>) {
        if !is_data_type(node, self.source) {
            self.generated(node);
            let members = node.child_by_field_name("body").map(named_children);
            let constructors = members
                .unwrap_or_default()
                .into_iter()
                .filter(|member| member.kind() == "constructor_declaration");
            for member in constructors {
                self.parameters(member, InjectionSite::Constructor);
            }
        }
        if let Some(body) = node.child_by_field_name("body") {
            self.collect_body(body);
        }
    }

    /// Lombok only contributes constructors with collaborator fields.
    fn generated(&mut self, node: Node<'_>) {
        let is_service = |ty: &Node<'_>| {
            let label = node_text(*ty, self.source);
            !PLAIN_TYPES.holds(label)
                || self.links.is_some_and(|links| {
                    PLAIN_TYPES.has_project_type(
                        label,
                        &Site::new(self.file, ty.byte_range()),
                        links,
                    )
                })
        };
        let mut constructors = generated_constructors(node, self.source);
        for types in &mut constructors {
            types.retain(is_service);
        }
        for types in constructors.into_iter().filter(|types| !types.is_empty()) {
            self.push(InjectionSite::Constructor, node, types);
        }
    }

    /// The fields and methods that a container injects into.
    pub(crate) fn collect_body(&mut self, body: Node<'_>) {
        for child in named_children(body) {
            match child.kind() {
                "field_declaration" if is_injected(child, self.source) => self.field(child),
                "method_declaration" if is_injected(child, self.source) => {
                    self.parameters(child, InjectionSite::Field);
                }
                "enum_body_declarations" => self.collect_body(child),
                _ => {}
            }
        }
    }

    fn parameters(&mut self, member: Node<'_>, site: InjectionSite) {
        let Some(parameters) = member.child_by_field_name("parameters") else {
            return;
        };
        let types: Vec<_> = named_children(parameters)
            .into_iter()
            .filter(|child| matches!(child.kind(), "formal_parameter" | "spread_parameter"))
            .filter_map(parameter_collaborator)
            .collect();
        if !types.is_empty() || site == InjectionSite::Constructor {
            self.push(site, member, types);
        }
    }

    fn field(&mut self, field: Node<'_>) {
        let Some(ty) = field
            .child_by_field_name("type")
            .filter(|ty| !node_text(*ty, self.source).is_empty())
        else {
            return;
        };
        let declarators = named_children(field)
            .into_iter()
            .filter(|child| child.kind() == "variable_declarator")
            .count()
            .max(1);
        for _ in 0..declarators {
            self.push(InjectionSite::Field, field, vec![ty]);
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

fn parameter_collaborator(parameter: Node<'_>) -> Option<Node<'_>> {
    parameter.child_by_field_name("type").or_else(|| {
        named_children(parameter)
            .into_iter()
            .find(|child| is_parameter_type_node(child.kind()))
    })
}

fn is_parameter_type_node(kind: &str) -> bool {
    matches!(
        kind,
        "type_identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "array_type"
            | "annotated_type"
    )
}
