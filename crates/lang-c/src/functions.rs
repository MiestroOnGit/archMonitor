use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &["function_definition"],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "do_statement",
        "switch_statement",
        "seh_try_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "do_statement",
    ],
    branch_kinds: &["case_statement"],
    branch_group_kinds: &["switch_statement"],
    catch_kinds: &["seh_except_clause"],
    ternary_kinds: &["conditional_expression"],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
