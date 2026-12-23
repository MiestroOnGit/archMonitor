//! How functions look in TypeScript and JavaScript.

use crate::functions::FunctionSyntax;

pub const FUNCTION_SYNTAX: FunctionSyntax = FunctionSyntax {
    function_kinds: &[
        "function_declaration",
        "function_expression",
        "generator_function",
        "generator_function_declaration",
        "method_definition",
        "arrow_function",
    ],
    outermost_kinds: &[],
    nest_kinds: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
        "switch_statement",
        "try_statement",
    ],
    decision_kinds: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
    ],
    branch_kinds: &["switch_case", "switch_default"],
    branch_group_kinds: &["switch_statement"],
    catch_kinds: &["catch_clause"],
    ternary_kinds: &["ternary_expression"],
    try_kinds: &[],
    boolean_kinds: &["binary_expression"],
};
