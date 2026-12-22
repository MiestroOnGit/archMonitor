use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &["function_definition", "lambda_expression"],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "for_range_loop",
        "while_statement",
        "do_statement",
        "switch_statement",
        "try_statement",
        "seh_try_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "for_statement",
        "for_range_loop",
        "while_statement",
        "do_statement",
    ],
    branch_kinds: &["case_statement"],
    branch_group_kinds: &["switch_statement"],
    catch_kinds: &["catch_clause", "seh_except_clause"],
    ternary_kinds: &["conditional_expression"],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
