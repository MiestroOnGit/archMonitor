use extract_common::{node_text, PlainTypes};
use tree_sitter::Node;

pub static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "bool",
        "byte",
        "sbyte",
        "short",
        "ushort",
        "int",
        "uint",
        "long",
        "ulong",
        "char",
        "float",
        "double",
        "decimal",
        "nint",
        "nuint",
        "string",
        "void",
        "BigInteger",
        "Boolean",
        "Byte",
        "Char",
        "Decimal",
        "Double",
        "Half",
        "Int16",
        "Int32",
        "Int64",
        "SByte",
        "Single",
        "String",
        "UInt16",
        "UInt32",
        "UInt64",
        "DateOnly",
        "DateTime",
        "DateTimeOffset",
        "TimeOnly",
        "TimeSpan",
    ],
    wrappers: &[
        "Dictionary",
        "HashSet",
        "ICollection",
        "IDictionary",
        "IEnumerable",
        "IList",
        "IReadOnlyCollection",
        "IReadOnlyDictionary",
        "IReadOnlyList",
        "IReadOnlySet",
        "ISet",
        "ImmutableArray",
        "ImmutableDictionary",
        "ImmutableHashSet",
        "ImmutableList",
        "List",
        "Nullable",
        "ref",
        "scoped",
    ],
};

pub fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

pub fn named_children<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

pub fn children<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

pub fn child_of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    named_children(node)
        .into_iter()
        .find(|child| child.kind() == kind)
}

pub fn has_modifier(node: Node<'_>, source: &str, modifier: &str) -> bool {
    named_children(node)
        .into_iter()
        .any(|child| child.kind() == "modifier" && node_text(child, source) == modifier)
}

pub fn attribute_names(node: Node<'_>, source: &str) -> Vec<String> {
    named_children(node)
        .into_iter()
        .filter(|child| child.kind() == "attribute_list")
        .flat_map(named_children)
        .filter(|child| child.kind() == "attribute")
        .filter_map(|attribute| {
            attribute
                .child_by_field_name("name")
                .map(|name| normalize_type_name(node_text(name, source)))
        })
        .collect()
}

pub fn simple_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

pub fn is_inject_attribute(name: &str) -> bool {
    simple_name(name) == "Inject"
}

pub fn declaration_name<'a>(node: Node<'a>, source: &'a str) -> Option<&'a str> {
    let name = node.child_by_field_name("name")?;
    if name.is_missing() || name.is_error() {
        return None;
    }
    let text = node_text(name, source).trim();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// The name of a namespace, without the comments and directives that may split it.
pub fn namespace_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|name| {
            dotted_name(name, source)
                .unwrap_or_else(|| normalize_type_name(node_text(name, source)))
        })
        .unwrap_or_default()
}

/// The identifiers of `A.B<T>.C` as `A.B.C`. `None` when a call or another
/// expression is in between.
pub fn dotted_name(node: Node<'_>, source: &str) -> Option<String> {
    let part = |field: &str| dotted_name(node.child_by_field_name(field)?, source);
    match node.kind() {
        "identifier" => Some(node_text(node, source).to_string()),
        "generic_name" => dotted_name(child_of_kind(node, "identifier")?, source),
        "qualified_name" => Some(format!("{}.{}", part("qualifier")?, part("name")?)),
        "member_access_expression" => Some(format!("{}.{}", part("expression")?, part("name")?)),
        "alias_qualified_name" => Some(format!("{}::{}", part("alias")?, part("name")?)),
        _ => None,
    }
}

fn text_without_spaces(node: Node<'_>, source: &str) -> String {
    node_text(node, source)
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

pub fn type_node_name(node: Node<'_>, source: &str) -> Option<String> {
    let name = match node.kind() {
        "identifier" | "predefined_type" => normalize_type_name(node_text(node, source)),
        "qualified_name" | "alias_qualified_name" | "generic_name" => {
            normalize_type_name(&text_without_spaces(node, source))
        }
        "nullable_type" | "array_type" | "pointer_type" | "ref_type" | "scoped_type" => {
            return nested_type_name(node, source);
        }
        _ => normalize_type_name(node_text(node, source)),
    };
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn nested_type_name(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(ty) = node.child_by_field_name("type") {
        return type_node_name(ty, source);
    }
    named_children(node)
        .into_iter()
        .find_map(|child| type_node_name(child, source))
}

pub fn normalize_type_name(raw: &str) -> String {
    let mut text = raw.trim().to_string();
    if let Some(idx) = text.find('<') {
        text.truncate(idx);
    }
    text = text.replace("[]", "");
    text = text.replace('?', "");
    text = text.replace('*', "");
    text.split_whitespace()
        .filter(|part| !matches!(*part, "ref" | "out" | "in" | "params" | "this"))
        .collect::<Vec<_>>()
        .join("")
}

pub fn is_type_declaration(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "struct_declaration"
    )
}

pub fn is_function_boundary(kind: &str) -> bool {
    matches!(
        kind,
        "method_declaration"
            | "constructor_declaration"
            | "local_function_statement"
            | "lambda_expression"
            | "anonymous_method_expression"
            | "destructor_declaration"
            | "operator_declaration"
            | "accessor_declaration"
    )
}

pub fn qualify(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

pub fn parent_package_name(package: &str) -> Option<String> {
    if package.is_empty() {
        return None;
    }
    package
        .rsplit_once('.')
        .map(|(parent, _)| parent.to_string())
}

/// Where C# looks for a name: the namespace of the code, then each one around
/// it, and last the global one, which is empty.
pub fn enclosing_namespaces(namespace: &str) -> impl Iterator<Item = &str> {
    let mut next = Some(namespace);
    std::iter::from_fn(move || {
        let current = next?;
        let parent = current.rsplit_once('.').map_or("", |(parent, _)| parent);
        next = (!current.is_empty()).then_some(parent);
        Some(current)
    })
}

/// The reference for `API.Port<int>` is on `Port`.
pub(crate) fn base_name(ty: Node<'_>) -> Option<Node<'_>> {
    match ty.kind() {
        "identifier" => Some(ty),
        "generic_name" => child_of_kind(ty, "identifier"),
        "qualified_name" | "alias_qualified_name" => base_name(ty.child_by_field_name("name")?),
        _ => None,
    }
}

/// Whether a declaration lists the parts of a value instead of collaborators.
pub fn is_data_type(node: Node<'_>) -> bool {
    matches!(node.kind(), "record_declaration" | "enum_declaration")
}

pub fn is_bcl_or_external_prefix(target: &str) -> bool {
    const PREFIXES: &[&str] = &["System.", "Microsoft.", "Windows."];
    PREFIXES.iter().any(|prefix| target.starts_with(prefix))
        || matches!(target, "System" | "Microsoft" | "Windows")
}

pub fn is_skipped_base(name: &str) -> bool {
    matches!(
        name,
        "object" | "Object" | "System.Object" | "ValueType" | "System.ValueType"
    )
}
