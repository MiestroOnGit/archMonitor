mod macros;
mod modules;
pub(crate) mod usage;

use extract_common::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &["function_item", "closure_expression"],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "loop_expression",
        "match_expression",
        "try_block",
    ],
    decision_kinds: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "loop_expression",
    ],
    branch_kinds: &["match_arm"],
    branch_group_kinds: &["match_expression"],
    catch_kinds: &[],
    ternary_kinds: &[],
    try_kinds: &["try_expression"],
    boolean_kinds: &["binary_expression", "let_chain"],
};
