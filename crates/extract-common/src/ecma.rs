//! What the TypeScript and JavaScript frontends share.

mod aliases;
mod functions;
mod jsonc;
mod paths;
mod references;
mod tsconfig;
mod usage;

pub use aliases::{Aliases, ConfigReader};
pub use functions::FUNCTION_SYNTAX;
pub use paths::{is_relative_specifier, looks_like_framework_alias, normalize_rel, parent_dir};
pub use usage::EcmaUsage;
