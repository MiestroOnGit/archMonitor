//! What the C and C++ frontends share: directory packages, `#include`
//! resolution, and the text that tree-sitter reads in place of a file.

mod arguments;
mod commands;
mod context;
mod includes;
mod initializer_conditionals;
mod lexemes;
mod macros;
mod packages;
mod readable;
mod system_headers;
mod test_names;
mod text;
mod type_macros;
mod usage;

pub use includes::{package_name_for_file, parse_include_path, resolve_includes, PendingInclude};
pub use initializer_conditionals::without_initializer_conditionals;
pub use packages::build_directory_packages;
pub use readable::{comments, file_metrics, readable, readable_cpp, tokens};
pub use test_names::TestNames;
pub use usage::{CUsage, CppUsage};
