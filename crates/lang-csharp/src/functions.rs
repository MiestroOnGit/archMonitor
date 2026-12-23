use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &[
        "method_declaration",
        "constructor_declaration",
        "local_function_statement",
        "lambda_expression",
        "anonymous_method_expression",
        "accessor_declaration",
        "operator_declaration",
        "conversion_operator_declaration",
        "destructor_declaration",
    ],
    // The value of a property or an indexer, as in `int Size => a ? 1 : 2;`.
    outermost_kinds: &["arrow_expression_clause"],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "foreach_statement",
        "while_statement",
        "do_statement",
        "switch_statement",
        "switch_expression",
        "try_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "for_statement",
        "foreach_statement",
        "while_statement",
        "do_statement",
    ],
    branch_kinds: &["switch_section", "switch_expression_arm"],
    branch_group_kinds: &["switch_statement", "switch_expression"],
    catch_kinds: &["catch_clause"],
    ternary_kinds: &["conditional_expression"],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
