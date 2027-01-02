//! Shared tree-sitter helpers and the frontend template-method pipeline.

pub mod c_family;
mod comments;
pub mod conditions;
mod data_types;
pub mod ecma;
mod functions;
mod jvm;
mod qualified;
pub use qualified::{jvm_values, qualified_library};
mod lookup;
mod metrics;
mod pipeline;
mod plain;
mod tokens;
mod ts;
pub mod usage;

pub use comments::comments_in;
pub use data_types::DataTypes;
pub use functions::{
    extract_functions, extract_tests, helper_bodies, mentions_tests, FunctionSyntax, TestStyle,
};
pub use jvm::JvmPeers;
pub use lookup::{keep_first_declarations, TypeLookup};
pub use metrics::{metrics_for_parsed_file, metrics_from_tree};
pub use pipeline::{for_each_parsed, for_each_read, run_frontend_pipeline, FrontendHooks};
pub use plain::{is_plain_literal, PlainTypes};
pub use tokens::{tokens_in, tokens_with};
pub use ts::{
    collect_error_diagnostics, has_error_nodes, is_type_parameter, language_from_fn, node_text,
    parse_source, walk_named, ParseFailure,
};

pub use tree_sitter::{Language, Node, Parser, Tree};
