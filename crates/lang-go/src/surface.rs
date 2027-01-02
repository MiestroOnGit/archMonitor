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
        if child.kind() != "type_declaration" {
            continue;
        }
        for spec in named_children(child) {
            let Some(name) = field_text(spec, "name", source) else {
                continue;
            };
            record(spec, GoSite::NamedType { name });
        }
    }
}
