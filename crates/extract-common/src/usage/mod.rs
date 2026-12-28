//! What the frontends share to tell which functions the code uses.
//!
//! The Java frontend finds the type of each expression itself. The others describe their syntax with [`UsageSyntax`], and [`usage_of`] resolves the names
//! whose receiver has a type that the code tells. Any other name counts for every function
//! that has it.

mod declared;
mod file_facts;
mod modules;
mod names;
mod read;
mod resolve;
mod syntax;
mod types;
mod words;

pub use declared::{bound_in, Named, Overrides, TypeDeclaration, TypeKind, Variable};
pub use modules::{
    module_beside, module_of_file, Import, Imported, ModuleNames, ModuleRules, PlainNames,
};
pub use names::{last_named, Naming, Value, Written};
pub use resolve::usage_of;
pub use syntax::{parse_as_is, OutsideTypes, Place, Traits, UsageSyntax};
pub use words::{names_in_text, use_of, words_in, words_left_out};

use archmonitor_plugin_api::{LanguageId, SourceFile};
use rayon::prelude::*;

/// What `read` makes of each file of a language, in order. It gets the index of the file.
pub fn read_files<T: Send>(
    files: &[SourceFile],
    language: &LanguageId,
    read: impl Fn(usize, &SourceFile) -> Option<T> + Sync,
) -> Vec<T> {
    let files = files.par_iter().enumerate();
    files
        .filter(|(_, file)| file.language == *language)
        .filter_map(|(index, file)| read(index, file))
        .collect()
}
