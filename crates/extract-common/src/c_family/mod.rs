//! What the C and C++ frontends share: directory packages and `#include`
//! resolution.

mod commands;
mod includes;
mod packages;
mod system_headers;

pub use includes::{package_name_for_file, parse_include_path, resolve_includes, PendingInclude};
pub use packages::build_directory_packages;
