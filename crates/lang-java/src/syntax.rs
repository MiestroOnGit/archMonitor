use extract_common::{node_text, PlainTypes};
use tree_sitter::Node;

pub static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "boolean",
        "byte",
        "short",
        "int",
        "long",
        "char",
        "float",
        "double",
        "void",
        "Boolean",
        "Byte",
        "Short",
        "Integer",
        "Long",
        "Character",
        "Float",
        "Double",
        "Void",
        "Number",
        "BigDecimal",
        "BigInteger",
        "String",
        "CharSequence",
        "Date",
        "Duration",
        "Instant",
        "LocalDate",
        "LocalDateTime",
        "LocalTime",
        "OffsetDateTime",
        "Period",
        "ZonedDateTime",
        "OptionalDouble",
        "OptionalInt",
        "OptionalLong",
    ],
    wrappers: &[
        "Collection",
        "Iterable",
        "List",
        "Map",
        "Optional",
        "Set",
        "SortedMap",
        "SortedSet",
        "extends",
        "super",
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

pub fn modifiers_of<'a>(node: Node<'a>) -> Option<Node<'a>> {
    child_of_kind(node, "modifiers")
}

pub fn has_modifier(node: Node<'_>, source: &str, modifier: &str) -> bool {
    let Some(modifiers) = modifiers_of(node) else {
        return false;
    };
    children(modifiers)
        .into_iter()
        .any(|child| !child.is_named() && node_text(child, source) == modifier)
        || named_children(modifiers)
            .into_iter()
            .any(|child| node_text(child, source) == modifier)
}

pub fn annotation_names(node: Node<'_>, source: &str) -> Vec<String> {
    let Some(modifiers) = modifiers_of(node) else {
        return Vec::new();
    };
    named_children(modifiers)
        .into_iter()
        .filter(|child| child.kind() == "annotation" || child.kind() == "marker_annotation")
        .filter_map(|annotation| {
            annotation
                .child_by_field_name("name")
                .map(|name| node_text(name, source).to_string())
        })
        .collect()
}

pub fn simple_annotation_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether lambdas implement the interface, which are no types of their own.
pub fn is_functional_interface(node: Node<'_>, source: &str) -> bool {
    annotation_names(node, source)
        .iter()
        .any(|name| simple_annotation_name(name) == "FunctionalInterface")
}

/// Whether a container sets the field or calls the method.
pub fn is_injected(member: Node<'_>, source: &str) -> bool {
    annotation_names(member, source).iter().any(|name| {
        matches!(
            simple_annotation_name(name),
            "Inject" | "Autowired" | "Resource"
        )
    })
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

pub fn package_name(root: Node<'_>, source: &str) -> String {
    for child in named_children(root) {
        if child.kind() != "package_declaration" {
            continue;
        }
        let name = package_declaration_name(child, source);
        if !name.is_empty() {
            return name;
        }
    }
    String::new()
}

fn package_declaration_name(node: Node<'_>, source: &str) -> String {
    for part in named_children(node) {
        if let Some(name) = package_part_name(part, source) {
            return name;
        }
    }
    String::new()
}

fn package_part_name(part: Node<'_>, source: &str) -> Option<String> {
    if part.kind() != "identifier" && part.kind() != "scoped_identifier" {
        return None;
    }
    let text = node_text(part, source).trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

pub fn dotted_name(node: Node<'_>, source: &str) -> String {
    node_text(node, source)
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

/// The identifiers of `a.b.C<T>.D` as `a.b.C.D`. `None` when a call or another
/// expression is in between.
pub fn qualified_name(node: Node<'_>, source: &str) -> Option<String> {
    let parts: Vec<Node<'_>> = named_children(node)
        .into_iter()
        .filter(|child| !child.kind().ends_with("annotation"))
        .collect();
    match (node.kind(), parts.as_slice()) {
        ("identifier" | "type_identifier", _) => Some(node_text(node, source).to_string()),
        ("generic_type", [name, ..]) => qualified_name(*name, source),
        ("scoped_type_identifier" | "scoped_identifier" | "field_access", [scope, name]) => {
            let scope = qualified_name(*scope, source)?;
            Some(format!("{scope}.{}", qualified_name(*name, source)?))
        }
        _ => None,
    }
}

pub fn type_node_name<'a>(node: Node<'a>, source: &str) -> Option<(String, Node<'a>)> {
    match node.kind() {
        "type_identifier" | "identifier" | "scoped_type_identifier" | "scoped_identifier" => {
            let name = dotted_name(node, source);
            if name.is_empty() {
                None
            } else {
                let last = named_children(node)
                    .into_iter()
                    .rev()
                    .find(|part| matches!(part.kind(), "type_identifier" | "identifier"))
                    .unwrap_or(node);
                Some((name, last))
            }
        }
        "generic_type" => named_children(node)
            .into_iter()
            .find(|child| {
                matches!(
                    child.kind(),
                    "type_identifier" | "scoped_type_identifier" | "generic_type"
                )
            })
            .and_then(|child| type_node_name(child, source)),
        "annotated_type" => named_children(node)
            .into_iter()
            .rev()
            .find_map(|child| type_node_name(child, source)),
        "array_type" => node
            .child_by_field_name("element")
            .and_then(|element| type_node_name(element, source))
            .or_else(|| {
                named_children(node)
                    .into_iter()
                    .find_map(|child| type_node_name(child, source))
            }),
        "superclass" | "super_interfaces" | "extends_interfaces" | "type_list" => {
            named_children(node)
                .into_iter()
                .find_map(|child| type_node_name(child, source))
        }
        _ => None,
    }
}

/// A type as written, unless it carries a value, as `int` and `List<String>` do.
pub fn collaborator_type<'a>(ty: Node<'a>, source: &str) -> Option<Node<'a>> {
    (!PLAIN_TYPES.holds(node_text(ty, source))).then_some(ty)
}

/// Whether a declaration lists the parts of a value instead of collaborators. `@Data`
/// and `@Value` are Lombok's records.
pub fn is_data_type(node: Node<'_>, source: &str) -> bool {
    let is_data = |name: &String| matches!(simple_annotation_name(name), "Data" | "Value");
    matches!(node.kind(), "record_declaration" | "enum_declaration")
        || annotation_names(node, source).iter().any(is_data)
}

pub fn is_type_declaration(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
    )
}

pub fn is_function_boundary(kind: &str) -> bool {
    matches!(
        kind,
        "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "lambda_expression"
            | "static_initializer"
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

pub fn is_jdk_or_external_prefix(target: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "java.",
        "javax.",
        "jakarta.",
        "jdk.",
        "sun.",
        "com.sun.",
        "javafx.",
        "org.w3c.",
        "org.xml.",
        "org.ietf.",
        "org.omg.",
    ];
    PREFIXES.iter().any(|prefix| target.starts_with(prefix))
        || matches!(
            target,
            "java" | "javax" | "jakarta" | "jdk" | "sun" | "javafx"
        )
}
