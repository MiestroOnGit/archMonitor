use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &["function_definition", "lambda"],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "while_statement",
        "match_statement",
        "try_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
    ],
    branch_kinds: &["case_clause"],
    branch_group_kinds: &["match_statement"],
    catch_kinds: &["except_clause"],
    ternary_kinds: &["conditional_expression"],
    try_kinds: &[],
    boolean_kinds: &["boolean_operator"],
};
