//! Read one file: its package, imports, types, and qualified names.

use crate::packages::{add_file, package_id};
use crate::references::{collect_references, Reference};
use crate::syntax::{
    child_of_kind, joined_identifiers, last_identifier, line_of, named_children, type_name,
};
use crate::types::{collect_types, PlatformType, Supertype, TypeWalk};
use archmonitor_plugin_api::{LanguageFacts, PackageId, Site, SourceFile};
use extract_common::node_text;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Tree};

pub(crate) struct PendingFile {
    pub(crate) path: PathBuf,
    pub(crate) package: String,
    pub(crate) imports: Vec<Import>,
    pub(crate) supertypes: Vec<Supertype>,
    pub(crate) platform_types: Vec<PlatformType>,
    pub(crate) data_types: Vec<(String, Site)>,
    pub(crate) declarations: Vec<(Site, usize)>,
    pub(crate) injections: Vec<Vec<Option<Site>>>,
    pub(crate) references: Vec<Reference>,
    /// Names of top-level functions and properties.
    pub(crate) top_level: Vec<String>,
    /// Name and target of each `typealias`.
    pub(crate) type_aliases: Vec<(String, String)>,
}

impl PendingFile {
    pub(crate) fn package_id(&self) -> PackageId {
        package_id(&self.package)
    }
}

pub(crate) struct Import {
    /// Dotted name without `.*`.
    pub(crate) path: String,
    pub(crate) site: Option<Site>,
    pub(crate) wildcard: bool,
    pub(crate) alias: Option<String>,
    pub(crate) line: u32,
}

impl Import {
    /// The name that code in this file uses for the import.
    pub(crate) fn local_name(&self) -> &str {
        match &self.alias {
            Some(alias) => alias,
            None => self.path.rsplit('.').next().unwrap_or(&self.path),
        }
    }

    pub(crate) fn target(&self) -> String {
        if self.wildcard {
            format!("{}.*", self.path)
        } else {
            self.path.clone()
        }
    }
}

pub(crate) fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
) -> PendingFile {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let package = child_of_kind(root, "package_header")
        .and_then(|header| child_of_kind(header, "qualified_identifier"))
        .map(|name| joined_identifiers(name, source))
        .unwrap_or_default();
    add_file(facts, &package, &file.relative_path);
    let imports = named_children(root)
        .into_iter()
        .filter(|child| child.kind() == "import")
        .filter_map(|child| import(child, source, &file.relative_path))
        .collect();
    let mut walk = TypeWalk::new(source, &file.relative_path, &package);
    collect_types(root, &mut walk, facts);
    PendingFile {
        path: file.relative_path.clone(),
        supertypes: walk.supertypes,
        platform_types: walk.platform_types,
        data_types: walk.data_types,
        declarations: walk.declarations,
        injections: walk.injections,
        references: collect_references(root, source),
        top_level: named_children(root)
            .into_iter()
            .filter_map(|child| top_level_name(child, source))
            .collect(),
        type_aliases: named_children(root)
            .into_iter()
            .filter(|child| child.kind() == "type_alias")
            .filter_map(|child| type_alias(child, source))
            .collect(),
        package,
        imports,
    }
}

fn top_level_name(node: Node<'_>, source: &str) -> Option<String> {
    let name = match node.kind() {
        "function_declaration" => node.child_by_field_name("name")?,
        "property_declaration" => {
            child_of_kind(child_of_kind(node, "variable_declaration")?, "identifier")?
        }
        _ => return None,
    };
    Some(node_text(name, source).trim_matches('`').to_string())
}

fn type_alias(node: Node<'_>, source: &str) -> Option<(String, String)> {
    let name = node_text(node.child_by_field_name("type")?, source);
    let mut children = named_children(node).into_iter();
    let target = children.find_map(|child| type_name(child, source))?;
    Some((name.trim_matches('`').to_string(), target))
}

fn import(node: Node<'_>, source: &str, file: &Path) -> Option<Import> {
    let name = child_of_kind(node, "qualified_identifier")?;
    Some(Import {
        path: joined_identifiers(name, source),
        site: last_identifier(name).map(|token| Site::new(file, token.byte_range())),
        wildcard: node_text(node, source).trim_end().ends_with('*'),
        alias: child_of_kind(node, "identifier").map(|alias| node_text(alias, source).to_string()),
        line: line_of(node),
    })
}
