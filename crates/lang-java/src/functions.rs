use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &[
        "method_declaration",
        "constructor_declaration",
        "compact_constructor_declaration",
        "lambda_expression",
    ],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "enhanced_for_statement",
        "while_statement",
        "do_statement",
        "switch_expression",
        "try_statement",
        "try_with_resources_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "for_statement",
        "enhanced_for_statement",
        "while_statement",
        "do_statement",
    ],
    branch_kinds: &["switch_block_statement_group", "switch_rule"],
    // `switch_expression` holds the selector and this block, for both forms.
    branch_group_kinds: &["switch_block"],
    catch_kinds: &["catch_clause"],
    ternary_kinds: &["ternary_expression"],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
