use crate::paths::{children, is_constructor_name, line_of, named_children, type_site, UseItem};
use crate::pending::{Collected, Parameter, PendingInjection};
use archmonitor_plugin_api::Site;
use extract_common::{node_text, DataTypes, Node, PlainTypes};
use std::path::Path;

pub(crate) static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "bool",
        "char",
        "f32",
        "f64",
        "i8",
        "i16",
        "i32",
        "i64",
        "i128",
        "isize",
        "str",
        "u8",
        "u16",
        "u32",
        "u64",
        "u128",
        "usize",
        "NonZeroU8",
        "NonZeroU16",
        "NonZeroU32",
        "NonZeroU64",
        "NonZeroUsize",
        "String",
        "ToString",
        "Duration",
        "Instant",
        "SystemTime",
    ],
    wrappers: &[
        "Arc",
        "AsRef",
        "BTreeMap",
        "BTreeSet",
        "Box",
        "Cow",
        "HashMap",
        "HashSet",
        "Into",
        "IntoIterator",
        "Item",
        "Iterator",
        "Option",
        "Rc",
        "Vec",
        "VecDeque",
        "dyn",
        "impl",
        "mut",
    ],
};

pub(crate) fn collect_impl_injections(
    body: Node<'_>,
    source: &str,
    file: &Path,
    module: &str,
    collected: &mut Collected,
    type_path: &[String],
    aliases: &[UseItem],
) {
    let Some(type_name) = type_path.last().map(String::as_str) else {
        return;
    };
    let site = InjectionSite {
        source,
        file,
        module,
        type_name,
        type_path,
        type_site: body
            .parent()
            .and_then(|node| type_site(file, node.child_by_field_name("type")?)),
        aliases,
    };
    for child in children(body) {
        record_constructor(child, collected, &site);
    }
}

struct InjectionSite<'a> {
    source: &'a str,
    file: &'a Path,
    module: &'a str,
    type_name: &'a str,
    type_path: &'a [String],
    type_site: Option<Site>,
    aliases: &'a [UseItem],
}

fn record_constructor(child: Node<'_>, collected: &mut Collected, site: &InjectionSite<'_>) {
    if !is_function_item(child) {
        return;
    }
    let Some(name) = constructor_name(child, site.source) else {
        return;
    };
    if !is_constructor_name(name) {
        return;
    }
    let Some(parameters) = child.child_by_field_name("parameters") else {
        return;
    };
    let parameters = constructor_collaborators(child, parameters, site);
    collected.injections.push(PendingInjection {
        from_module: site.module.to_string(),
        type_name: site.type_name.to_string(),
        type_path: site.type_path.to_vec(),
        type_site: site.type_site.clone(),
        aliases: site.aliases.to_vec(),
        parameters,
        file: site.file.to_path_buf(),
        line: line_of(child),
    });
}

fn is_function_item(child: Node<'_>) -> bool {
    child.kind() == "function_item" || child.kind() == "function_signature_item"
}

fn constructor_name<'a>(child: Node<'_>, source: &'a str) -> Option<&'a str> {
    child
        .child_by_field_name("name")
        .map(|name_node| node_text(name_node, source))
}

fn constructor_collaborators(
    constructor: Node<'_>,
    parameters: Node<'_>,
    site: &InjectionSite<'_>,
) -> Vec<Parameter> {
    let source = site.source;
    named_children(parameters)
        .into_iter()
        .filter(|child| child.kind() == "parameter" && !is_self_parameter(*child, source))
        .map(|parameter| {
            let ty = parameter.child_by_field_name("type");
            let text = ty.map(|node| node_text(node, source).trim()).unwrap_or("_");
            Parameter {
                label: without_lifetimes(text),
                spelling: mask_lifetimes(text),
                site: ty.map(|node| Site::new(site.file, node.byte_range())),
                plain: is_plain_type(text, constructor, source),
            }
        })
        .collect()
}

/// Spaces keep the original byte offsets in types such as Option<&'a Plan>.
fn mask_lifetimes(text: &str) -> String {
    let mut masked = text.to_string();
    for (start, rest) in text.match_indices('\'') {
        let after = &text[start + rest.len()..];
        let end = after.trim_start_matches(|ch: char| ch.is_alphanumeric() || ch == '_');
        let range = start..text.len() - end.len();
        masked.replace_range(range.clone(), &" ".repeat(range.len()));
    }
    masked
}

/// Whether a type is a plain value such as `Option<&str>`, or a type parameter that
/// stands for one.
fn is_plain_type(ty: &str, constructor: Node<'_>, source: &str) -> bool {
    let ty = type_parameter_bounds(ty, constructor, source).unwrap_or(ty);
    PLAIN_TYPES.holds(&without_lifetimes(ty))
}

/// `Into<String>` for `S` in `fn new<S: Into<String>>(name: S)`.
fn type_parameter_bounds<'a>(
    name: &str,
    constructor: Node<'_>,
    source: &'a str,
) -> Option<&'a str> {
    let is_declaration =
        |node: &Node<'_>| matches!(node.kind(), "type_parameters" | "where_clause");
    let has_name = |node: Node<'_>, field: &str| {
        node.child_by_field_name(field)
            .is_some_and(|it| node_text(it, source) == name)
    };
    named_children(constructor)
        .into_iter()
        .filter(is_declaration)
        .flat_map(named_children)
        .filter(|it| has_name(*it, "name") || has_name(*it, "left"))
        .find_map(|it| it.child_by_field_name("bounds"))
        .map(|bounds| node_text(bounds, source))
}

/// Adds an enum to the types that may carry data. A variant such as
/// `Remote(Client)` holds a service, so the types inside are its parts.
pub(crate) fn record_data_type(
    node: Node<'_>,
    source: &str,
    site: Site,
    data_types: &mut DataTypes,
) {
    let name = node.child_by_field_name("name");
    let body = node.child_by_field_name("body");
    if let Some((name, body)) = name.zip(body).filter(|_| node.kind() == "enum_item") {
        let parts = named_children(body)
            .into_iter()
            .filter_map(|variant| variant.child_by_field_name("body"))
            .map(|fields| {
                (
                    mask_lifetimes(node_text(fields, source)),
                    Some(Site::new(&site.file, fields.byte_range())),
                )
            })
            .collect();
        data_types.declare_with_parts(node_text(name, source), parts, site);
    }
}

/// `&str` for `&'a str`.
fn without_lifetimes(ty: &str) -> String {
    let is_name_char = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut parts = ty.split('\'');
    let start = parts.next().unwrap_or_default().to_string();
    parts.fold(start, |text, part| {
        text + part.trim_start_matches(is_name_char).trim_start()
    })
}

fn is_self_parameter(child: Node<'_>, source: &str) -> bool {
    let Some(pattern) = child.child_by_field_name("pattern") else {
        return false;
    };
    pattern.kind() == "self" || node_text(pattern, source) == "self"
}
