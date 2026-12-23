//! What the TypeScript and JavaScript frontends share.

mod functions;
mod jsonc;
mod paths;
mod tsconfig;

pub use functions::FUNCTION_SYNTAX;
pub use paths::{is_relative_specifier, looks_like_framework_alias, normalize_rel, parent_dir};
pub use tsconfig::{load_compiler_options, map_alias, CompilerOptions};
