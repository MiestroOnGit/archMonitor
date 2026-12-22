use extract_common::FunctionSyntax;

/// Lambdas are left out: `items.forEach { … }` is a loop body to its reader, so
/// it counts toward the function around it. Outside one, it stands for itself.
pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &[
        "function_declaration",
        "anonymous_function",
        "secondary_constructor",
        "anonymous_initializer",
        "getter",
        "setter",
    ],
    outermost_kinds: &["lambda_literal"],
    nest_kinds: &[
        "if_expression",
        "for_statement",
        "while_statement",
        "do_while_statement",
        "when_expression",
        "try_expression",
    ],
    decision_kinds: &[
        "if_expression",
        "for_statement",
        "while_statement",
        "do_while_statement",
    ],
    branch_kinds: &["when_entry"],
    branch_group_kinds: &["when_expression"],
    catch_kinds: &["catch_block"],
    ternary_kinds: &[],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
