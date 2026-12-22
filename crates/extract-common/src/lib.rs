//! Shared tree-sitter helpers and the frontend template-method pipeline.

mod comments;
mod functions;
mod jvm;
mod metrics;
mod pipeline;
mod ts;

pub use comments::comments_in;
pub use functions::{extract_functions, FunctionSyntax};
pub use jvm::JvmPeers;
pub use metrics::{metrics_for_parsed_file, metrics_from_tree};
pub use pipeline::{run_frontend_pipeline, FrontendHooks};
pub use ts::{
    collect_error_diagnostics, has_error_nodes, language_from_fn, node_text, parse_source,
    walk_named, ParseFailure,
};

pub use tree_sitter::{Language, Node, Parser, Tree};
