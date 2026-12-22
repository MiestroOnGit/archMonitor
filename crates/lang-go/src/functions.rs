use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &["function_declaration", "method_declaration", "func_literal"],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
    ],
    decision_kinds: &["if_statement", "for_statement"],
    branch_kinds: &[
        "expression_case",
        "type_case",
        "communication_case",
        "default_case",
    ],
    branch_group_kinds: &[
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
    ],
    catch_kinds: &[],
    ternary_kinds: &[],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
