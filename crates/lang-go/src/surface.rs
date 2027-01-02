use crate::{
    packages::package_id,
    syntax::{field_text, line_of, named_children},
};
use archmonitor_plugin_api::{GoFact, GoSite, LanguageFacts, SourceFile};
use tree_sitter::Node;

pub(crate) fn collect(root: Node<'_>, file: &SourceFile, package: &str, facts: &mut LanguageFacts) {
    let mut record = |node, site| {
        facts.go.push(GoFact {
            package: package_id(package),
            file: file.relative_path.clone(),
            line: line_of(node),
            site,
        })
    };
    let source = &file.contents;
    for child in named_children(root) {
        match child.kind() {
            "function_declaration" | "method_declaration" => record(child, GoSite::Function),
            "const_declaration" | "var_declaration" => record(child, GoSite::Value),
            "type_declaration" => record_types(child, source, &mut record),
            _ => {}
        }
    }
}

fn record_types<'a>(child: Node<'a>, source: &str, record: &mut impl FnMut(Node<'a>, GoSite)) {
    use archmonitor_plugin_api::TypeKind;

    for spec in named_children(child) {
        let Some(name) = field_text(spec, "name", source) else {
            continue;
        };
        let kind = match spec.child_by_field_name("type").map(|ty| ty.kind()) {
            Some("struct_type") => Some(TypeKind::Struct),
            Some("interface_type") => Some(TypeKind::Interface),
            _ => None,
        };
        record(spec, GoSite::NamedType { name, kind });
    }
}
