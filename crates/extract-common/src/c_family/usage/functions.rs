//! The functions that C and C++ code declares.

use super::super::context::is_macro_name;
use super::{child_of_kind, inner_declarator};
use crate::ts::node_text;
use crate::usage::{Named, Overrides, Place};
use tree_sitter::Node;

/// Functions that the system or a tool calls.
const CALLED_BY_NAME: &[&str] = &[
    "DllMain",
    "LLVMFuzzerInitialize",
    "LLVMFuzzerTestOneInput",
    "WinMain",
    "main",
    "wWinMain",
    "wmain",
];

/// Words in an attribute that keep a function that no code calls.
const KEEPING: &[&str] = &[
    "constructor",
    "destructor",
    "dllexport",
    "interrupt",
    "section",
    "used",
    "visibility",
];

/// Macros of Qt that let its meta object call a method.
const QT_CALLED: &[&str] = &["Q_INVOKABLE", "Q_SCRIPTABLE"];

/// The function that this node declares, or announces as a prototype does.
pub(super) fn function<'t>(place: &Place<'t, '_>, is_cpp: bool) -> Option<Named<'t>> {
    let node = place.node;
    let is_definition = match node.kind() {
        "function_definition" => true,
        // `Shop shop(total());`, and calls behind a macro that the grammar cannot read.
        "declaration" if is_in_block(place) => return None,
        "declaration" | "field_declaration" => false,
        _ => return None,
    };
    let declarator = function_declarator(node.child_by_field_name("declarator")?)?;
    let name = name_of(declarator.child_by_field_name("declarator")?)?;
    // A constructor or a conversion has no type, and a macro that looks like a function in C
    // neither.
    let ty = node.child_by_field_name("type");
    let text = node_text(name, place.source);
    if ty.is_none() && (is_cpp || is_macro_name(text)) || is_behind_macro(place, name) {
        return None;
    }
    let list = declarator.child_by_field_name("parameters");
    let parameters = list.map(|list| Parameters::read(list, place.source));
    let is_deleted = child_of_kind(node, "delete_method_clause").is_some();
    let trailing = child_of_kind(declarator, "trailing_return_type");
    let is_inferred = |ty: &Node<'_>| ty.kind() == "placeholder_type_specifier";
    Some(Named {
        // The defaults may only be in a header, so any argument may be missing.
        arguments: parameters.as_ref().map(|it| (0, it.most)),
        parameters: parameters.map(|it| it.types),
        returns: trailing
            .and_then(|it| it.named_child(0))
            .or(ty.filter(|ty| !is_inferred(ty))),
        is_entry_point: ty.is_none() || is_kept(place, declarator) || is_called_by_name(text),
        is_prototype: !is_definition || is_deleted,
        overrides: overrides(place, declarator),
        ..Named::new(name)
    })
}

/// Whether something that no code shows calls a function with this name.
fn is_called_by_name(name: &str) -> bool {
    CALLED_BY_NAME.contains(&name) || is_macro_name(name) || is_slot_by_name(name)
}

/// Whether this is the name in `__ Load(a, 5);`, where a macro stands for `masm->`. The
/// grammar takes it for a variable or a prototype.
pub(super) fn is_behind_macro(place: &Place<'_, '_>, name: Node<'_>) -> bool {
    let is_name = |ch: char| ch.is_alphanumeric() || ch == '_';
    let before = &place.source[..name.start_byte()];
    let word = before.trim_end();
    let start = word.rfind(|ch| !is_name(ch)).map_or(0, |at| at + 1);
    let word = word.get(start..).unwrap_or("");
    let is_short = !word.is_empty() && word.bytes().all(|it| it == b'_');
    if before.ends_with(is_name) || !(is_short || is_macro_name(word)) {
        return false;
    }
    let after = place.source[name.end_byte()..].trim_start();
    // Outside of a block, a name in capitals may be the type of a function.
    after.starts_with(['(', '<']) && (is_short || is_in_block(place))
}

/// Whether the code around is that of a function, and not a class in it.
pub(super) fn is_in_block(place: &Place<'_, '_>) -> bool {
    let block = place.nearest(&["compound_statement", "field_declaration_list"]);
    block.is_some_and(|it| it.kind() == "compound_statement")
}

/// The declarator of the function in `Shop *add()`. A pointer to a function is a variable.
pub(super) fn function_declarator(mut declarator: Node<'_>) -> Option<Node<'_>> {
    loop {
        if declarator.kind() == "function_declarator" {
            let inner = declarator.child_by_field_name("declarator")?;
            // `(*run)(int)`, but not the `(total)(int)` that keeps a macro away.
            let is_pointer = inner.kind() == "parenthesized_declarator"
                && inner
                    .named_child(0)
                    .is_some_and(|it| it.kind() != "identifier");
            return (!is_pointer).then_some(declarator);
        }
        if declarator.kind() == "init_declarator" {
            return None;
        }
        declarator = inner_declarator(declarator)?;
    }
}

/// `add` of `ns::Shop::add`. Operators and destructors have no name to call.
fn name_of(mut declarator: Node<'_>) -> Option<Node<'_>> {
    loop {
        declarator = match declarator.kind() {
            "field_identifier" | "identifier" => return Some(declarator),
            "qualified_identifier" | "template_function" | "template_method" => {
                declarator.child_by_field_name("name")?
            }
            "parenthesized_declarator" => declarator.named_child(0)?,
            _ => return None,
        }
    }
}

fn overrides(place: &Place<'_, '_>, declarator: Node<'_>) -> Overrides {
    let has_marker =
        |declarator: Node<'_>| child_of_kind(declarator, "virtual_specifier").is_some();
    if has_marker(declarator) {
        return Overrides::Yes;
    }
    let specifier = child_of_kind(place.node, "storage_class_specifier");
    if specifier.is_some_and(|it| node_text(it, place.source) == "static") {
        return Overrides::No;
    }
    // A class that marks one of them marks each.
    let class = place
        .parent()
        .filter(|it| it.kind() == "field_declaration_list");
    let members = class.map(|class| class.named_children(&mut class.walk()).collect::<Vec<_>>());
    let mut declarators = members.into_iter().flatten().filter_map(|member| {
        let declarator = member.child_by_field_name("declarator")?;
        function_declarator(declarator)
    });
    match declarators.any(has_marker) {
        true => Overrides::No,
        false => Overrides::Unknown,
    }
}

/// Whether something in front of the function says that it has other callers.
fn is_kept(place: &Place<'_, '_>, declarator: Node<'_>) -> bool {
    let node = place.node;
    let extern_c = place.nearest(&["linkage_specification"]);
    if extern_c.is_some() && node.kind() == "function_definition" {
        return true;
    }
    let mut parts = node.named_children(&mut node.walk()).collect::<Vec<_>>();
    parts.extend(declarator.named_children(&mut declarator.walk()));
    let is_attribute =
        |it: &Node<'_>| it.kind().starts_with("attribute") || it.kind() == "ms_declspec_modifier";
    let is_keeping = |it: Node<'_>| {
        let text = node_text(it, place.source);
        KEEPING.iter().any(|word| text.contains(word))
    };
    if parts.into_iter().filter(is_attribute).any(is_keeping) {
        return true;
    }
    // The grammar does not see the macro in `Q_INVOKABLE int total();`.
    let before = place
        .file
        .contents
        .get(..declarator.start_byte())
        .unwrap_or("");
    let start = before.rfind([';', '{', '}']).map_or(0, |at| at + 1);
    let mut words = before[start..].split_whitespace();
    if words.any(|word| QT_CALLED.contains(&word)) {
        return true;
    }
    // The bus calls the slots of such a class.
    let class = place.nearest(&["class_specifier"]);
    let class = class.and_then(|class| place.file.contents.get(class.byte_range()));
    class.is_some_and(|class| class.contains("Q_CLASSINFO(\"D-Bus "))
}

/// `on_button_clicked`, which Qt connects by its name.
fn is_slot_by_name(name: &str) -> bool {
    let rest = name.strip_prefix("on_");
    rest.is_some_and(|rest| rest.contains('_'))
}

struct Parameters {
    types: Vec<String>,
    /// The greatest number of arguments.
    most: u32,
}

impl Parameters {
    fn read(list: Node<'_>, source: &str) -> Self {
        let mut types = Vec::new();
        let mut has_more = false;
        for parameter in list.children(&mut list.walk()) {
            has_more |= matches!(
                parameter.kind(),
                "..." | "variadic_parameter" | "variadic_parameter_declaration"
            );
            if parameter.kind().ends_with("parameter_declaration") {
                types.push(parameter_type(parameter, source));
            }
        }
        if types == ["void"] {
            types.clear();
        }
        let most = match has_more {
            true => u32::MAX,
            false => types.len() as u32,
        };
        if has_more {
            types.push("...".to_string());
        }
        Self { types, most }
    }
}

/// `const Shop &` of `const Shop &shop = other`.
fn parameter_type(parameter: Node<'_>, source: &str) -> String {
    let mut end = parameter.end_byte();
    if let Some(default) = parameter.child_by_field_name("default_value") {
        let before = &source[parameter.start_byte()..default.start_byte()];
        end = parameter.start_byte() + before.rfind('=').unwrap_or(before.len());
    }
    let mut name = parameter.child_by_field_name("declarator");
    while let Some(inner) = name.and_then(inner_declarator) {
        name = Some(inner);
    }
    let name = name.filter(|it| it.kind() == "identifier");
    let (before, after) = match name {
        Some(name) => (name.start_byte(), name.end_byte()),
        None => (end, end),
    };
    let text = format!(
        "{}{}",
        &source[parameter.start_byte()..before],
        &source[after..end]
    );
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
