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
            "function_declaration" | "method_declaration" => {
                record(child, GoSite::Function);
                results(child, source, &mut record);
            }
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

fn results<'a>(function: Node<'a>, source: &str, record: &mut impl FnMut(Node<'a>, GoSite)) {
    use std::collections::BTreeSet;
    let Some(name) = field_text(function, "name", source) else {
        return;
    };
    if !name.starts_with(char::is_uppercase) {
        return;
    }
    let mut outputs = BTreeSet::new();
    for result in crate::syntax::result_types(function) {
        local_types(result, source, &mut outputs);
    }
    if let Some(list) = function.child_by_field_name("type_parameters") {
        for param in named_children(list) {
            let mut cursor = param.walk();
            for token in param.children_by_field_name("name", &mut cursor) {
                outputs.remove(extract_common::node_text(token, source));
            }
        }
    }
    for ty in outputs {
        record(
            function,
            GoSite::Return {
                function: name.clone(),
                name: ty.to_string(),
            },
        );
    }
}

fn local_types<'a>(
    node: Node<'_>,
    source: &'a str,
    names: &mut std::collections::BTreeSet<&'a str>,
) {
    match node.kind() {
        "qualified_type" => {}
        "type_identifier" => {
            let name = extract_common::node_text(node, source);
            if !name.starts_with(char::is_uppercase) {
                names.insert(name);
            }
        }
        _ => {
            for child in named_children(node) {
                local_types(child, source, names);
            }
        }
    }
}

pub(crate) fn qualified(root: Node<'_>, source: &str) -> Vec<(crate::syntax::TypeRef, u32)> {
    let mut names = Vec::new();
    extract_common::walk_named(root, &mut |node| {
        if node.kind() == "qualified_type" {
            if let Some(ty) = crate::syntax::TypeRef::read(node, source) {
                names.push((ty, line_of(node)));
            }
        }
    });
    names
}
