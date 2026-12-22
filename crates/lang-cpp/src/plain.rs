//! Parameters that carry a value instead of a collaborator.

use extract_common::{node_text, walk_named, PlainTypes};
use tree_sitter::Node;

pub(crate) static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "bool",
        "char",
        "char8_t",
        "char16_t",
        "char32_t",
        "double",
        "float",
        "int",
        "long",
        "short",
        "signed",
        "unsigned",
        "wchar_t",
        "byte",
        "int8_t",
        "int16_t",
        "int32_t",
        "int64_t",
        "intptr_t",
        "ptrdiff_t",
        "size_t",
        "ssize_t",
        "uint8_t",
        "uint16_t",
        "uint32_t",
        "uint64_t",
        "uintptr_t",
        "string",
        "string_view",
        "u8string",
        "u16string",
        "u32string",
        "wstring",
        "wstring_view",
        "days",
        "hours",
        "microseconds",
        "milliseconds",
        "minutes",
        "nanoseconds",
        "seconds",
    ],
    wrappers: &[
        "array",
        "const",
        "deque",
        "enum",
        "initializer_list",
        "list",
        "map",
        "optional",
        "pair",
        "set",
        "span",
        "tuple",
        "unordered_map",
        "unordered_set",
        "vector",
    ],
};

/// Whether a parameter is a string, number, boolean, or time, or a collection of
/// them.
pub(crate) fn is_plain_parameter(parameter: Node<'_>, source: &str) -> bool {
    let ty = parameter.child_by_field_name("type");
    ty.is_some_and(|ty| PLAIN_TYPES.holds(node_text(ty, source))) && !is_function_pointer(parameter)
}

/// `int (*next)(Repo*)` takes a function, although its type is `int`.
pub(crate) fn is_function_pointer(parameter: Node<'_>) -> bool {
    let mut found = false;
    if let Some(declarator) = parameter.child_by_field_name("declarator") {
        walk_named(declarator, &mut |node| {
            found |= node.kind().ends_with("function_declarator");
        });
    }
    found
}
