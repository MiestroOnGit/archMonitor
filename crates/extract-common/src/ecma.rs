//! What the TypeScript and JavaScript frontends share.

mod aliases;
mod functions;
mod modules;
mod paths;
mod references;
mod tsconfig;
mod usage;
mod workspace;

pub use aliases::{Aliases, ConfigReader};
pub use functions::FUNCTION_SYNTAX;
pub use modules::{resolve_imports, PendingImport};
pub use paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    unquote,
};
pub use usage::EcmaUsage;
