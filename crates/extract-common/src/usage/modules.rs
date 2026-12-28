//! Modules, and how the code names them. A module is what a function outside of all types
//! belongs to: a file, a package, or a namespace.

use archmonitor_plugin_api::SourceFile;
use std::collections::HashSet;
use std::ops::Range;

/// What a file imports under a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    /// The module that has it.
    pub module: Vec<String>,
    /// Whether `module` starts in the project, as for a relative import. Then it is no
    /// library.
    pub is_ours: bool,
    pub what: Imported,
    /// Whether other files can get the name from this one.
    pub is_shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Imported {
    /// The module itself.
    Module,
    /// This function, type, or variable of it.
    Item(String),
    /// The same, or a module inside it.
    ItemOrModule(String),
    /// All that it has, without a name.
    Everything,
}

impl Import {
    /// One that names a whole module, or something of it, by a path from anywhere.
    pub fn new(name: impl Into<String>, module: Vec<String>, what: Imported) -> Self {
        Self {
            name: name.into(),
            module,
            is_ours: false,
            what,
            is_shared: true,
        }
    }

    pub fn everything(module: Vec<String>) -> Self {
        Self::new("*", module, Imported::Everything)
    }
}

/// Where a plain name such as `total` looks for a function outside of all types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainNames {
    /// In any module, because of code that the file does not show.
    Anywhere,
    /// In an import or in the file itself. It may also have the name in another way.
    ByImport,
    /// The same, and there is no other way.
    OnlyByImport,
    /// The same as `ByImport`, but if the arguments do not fit, the next place has it.
    Overloaded,
}

/// How a language names its modules.
#[derive(Clone, Copy, Debug)]
pub struct ModuleRules {
    pub plain_names: PlainNames,
    /// Whether a module may have a name from an import of its own.
    pub has_reexports: bool,
    /// Whether code can use the functions of its own module without an import.
    pub has_shared_files: bool,
    /// Stands in the path of a module for one with another name than its directory.
    pub root: Option<&'static str>,
    /// Whether a module of the project is the one with this path.
    pub is_named: fn(module: &[String], path: &[String]) -> bool,
    /// Whether the path is one of a library, when no module of the project has it.
    pub is_library: fn(modules: &ModuleNames, path: &[String]) -> bool,
}

/// The names of all modules of the project.
#[derive(Clone, Debug, Default)]
pub struct ModuleNames {
    pub paths: HashSet<Vec<String>>,
    /// Each part of the paths.
    pub parts: HashSet<String>,
}

impl Default for ModuleRules {
    fn default() -> Self {
        Self {
            plain_names: PlainNames::ByImport,
            has_reexports: true,
            has_shared_files: false,
            root: None,
            is_named: |module, path| module.ends_with(path),
            is_library: |_, _| false,
        }
    }
}

/// An import, and the bytes of the file that see it.
#[derive(Clone, Debug)]
pub(super) struct ScopedImport {
    pub(super) import: Import,
    pub(super) scope: Range<usize>,
}

/// A module as the code in a file names it.
#[derive(Clone, Debug)]
pub(super) struct ModulePath {
    /// Where the code does.
    pub(super) at: usize,
    pub(super) names: Vec<String>,
    /// Whether no import gives the first name another meaning, as after `crate::`.
    pub(super) is_whole: bool,
}

/// What the code of one file says about a module.
#[derive(Clone, Debug, Default)]
pub(super) struct ModuleRead {
    pub(super) path: Vec<String>,
    /// The names that something else than a function has there, such as one from an import.
    /// Behind it may be a function of another module.
    pub(super) others: Vec<String>,
    /// Whether an import gives it more names than the file shows.
    pub(super) has_more: bool,
}

/// The module that a path such as `../cart` names in a file, which goes up `levels` times
/// from its directory.
pub fn module_beside(file: &SourceFile, levels: usize, path: &[&str]) -> Vec<String> {
    let mut module = module_of_file(file, &[]);
    module.truncate(module.len().saturating_sub(1 + levels));
    module.extend(path.iter().map(|part| (*part).to_string()));
    module
}

/// The path of a file as the names of its directories and its own, without the ending.
/// One of `indexes` stands for its directory.
pub fn module_of_file(file: &SourceFile, indexes: &[&str]) -> Vec<String> {
    let path = file.relative_path.with_extension("");
    let parts = path.iter().map(|part| part.to_string_lossy().into_owned());
    let mut parts: Vec<String> = parts.collect();
    parts.pop_if(|last| indexes.contains(&last.as_str()));
    parts
}
