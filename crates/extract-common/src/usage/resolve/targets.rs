//! The functions that a name may stand for.

use super::modules::Found;
use super::Project;
use crate::usage::file_facts::{FileFacts, Looks, NamedUse};
use crate::usage::modules::{ModulePath, PlainNames, ScopedImport};
use crate::usage::types::Ty;
use archmonitor_plugin_api::{NameUse, UseTarget};
use std::collections::HashSet;

/// What a plain name in a type stands for.
pub(super) enum Around<'a> {
    Methods(Vec<usize>, Vec<&'a Ty>),
    Field,
    /// Nobody can tell, because of something like a lambda with a receiver.
    Unclear,
    /// No type around it has the name.
    Nothing,
}

struct NamesOfFile<'a> {
    index: usize,
    /// The type of each expression.
    types: Vec<Ty>,
    /// The names in its imports.
    mentioned: HashSet<&'a str>,
    contexts: &'a [Vec<String>],
    imports: &'a [ScopedImport],
    paths: &'a [ModulePath],
}

impl Project {
    /// The methods with this name in the innermost type around a place that has one, with
    /// what those that are elsewhere return.
    pub(super) fn around(&self, name: &str, context: &[String]) -> Around<'_> {
        for owner in context.iter().rev() {
            if owner.is_empty() {
                return Around::Unclear;
            }
            let (methods, elsewhere) = self.types.methods(owner, name);
            if !(methods.is_empty() && elsewhere.is_empty()) {
                return Around::Methods(methods, elsewhere);
            }
            if self.traits.has_plain_fields && self.types.field(owner, name).is_some() {
                return Around::Field;
            }
        }
        Around::Nothing
    }

    pub(super) fn uses(&self, file: FileFacts) -> Vec<NameUse> {
        let mentioned = file.uses.iter();
        let mentioned = mentioned.filter(|named| matches!(named.looks, Looks::Nowhere));
        let names = NamesOfFile {
            index: file.index,
            types: self.expressions(&file),
            mentioned: mentioned.map(|named| named.text.as_str()).collect(),
            contexts: &file.contexts,
            imports: &file.imports,
            paths: &file.paths,
        };
        let uses = file.uses.iter().map(|named| NameUse {
            target: self.target(named, &names),
            ..named.name.clone()
        });
        let mut uses: Vec<NameUse> = uses.collect();
        uses.extend(file.words);
        uses
    }

    fn target(&self, named: &NamedUse, file: &NamesOfFile<'_>) -> UseTarget {
        let name = named.text.as_str();
        match named.looks {
            Looks::Anywhere => UseTarget::Unknown,
            Looks::Nowhere => UseTarget::Mention,
            Looks::Free => self.free(named, file),
            Looks::InModule(module) => {
                let found = self.in_module_of(name, module, file);
                found.unwrap_or(UseTarget::Outside)
            }
            Looks::Imported(import) => {
                let found = self.of_import(&file.imports[import].import);
                target_of(found).unwrap_or(UseTarget::Unknown)
            }
            Looks::In(receiver, module) | Looks::Directly(receiver, module) => {
                let other = match &file.types[receiver] {
                    Ty::Project(owner) => {
                        return self.fitting(named, self.types.methods(owner, name).0)
                    }
                    Ty::Wrapper if matches!(named.looks, Looks::In(..)) => {
                        return UseTarget::Unknown
                    }
                    Ty::Outside | Ty::Wrapper => UseTarget::Outside,
                    Ty::Unknown => UseTarget::Unknown,
                };
                self.in_module_of(name, module, file).unwrap_or(other)
            }
            Looks::Around(context) => match self.around(name, &file.contexts[context]) {
                Around::Methods(methods, _) => self.fitting(named, methods),
                Around::Field if named.name.arguments.is_none() => UseTarget::Outside,
                Around::Field | Around::Unclear => UseTarget::Unknown,
                Around::Nothing => self.beyond_types(named, file),
            },
        }
    }

    /// Whether an import may give the file a member of a type under this plain name.
    fn may_import(&self, name: &str, file: &NamesOfFile<'_>) -> bool {
        let is_silent = self.traits.has_silent_imports && !self.free.contains_key(name);
        is_silent || file.mentioned.contains(name)
    }

    /// A function outside of all types.
    fn free(&self, named: &NamedUse, file: &NamesOfFile<'_>) -> UseTarget {
        if let Some(target) = self.by_modules(named, file) {
            return target;
        }
        if self.has_peers {
            // Also one in a language that shares its code.
            return UseTarget::Outside;
        }
        let name = named.text.as_str();
        let free = self.free.get(name).map_or(&[][..], Vec::as_slice);
        let is_here = |function: &&usize| self.declarations[**function].file == file.index;
        // Without an import, the one of the file itself is meant.
        let is_narrow = !file.mentioned.contains(name) && free.iter().any(|it| is_here(&it));
        targets(free.iter().filter(|it| !is_narrow || is_here(it)))
    }

    /// A name that no type around it has.
    fn beyond_types(&self, named: &NamedUse, file: &NamesOfFile<'_>) -> UseTarget {
        let target = self.by_modules(named, file);
        target.unwrap_or_else(|| match self.may_import(&named.text, file) {
            true => UseTarget::Unknown,
            false => UseTarget::Outside,
        })
    }

    /// What the imports and the module of a file tell about a plain name. `None` if that is
    /// not enough.
    fn by_modules(&self, named: &NamedUse, file: &NamesOfFile<'_>) -> Option<UseTarget> {
        let (name, at) = (named.text.as_str(), named.name.start as usize);
        let rule = self.traits.modules.plain_names;
        if rule == PlainNames::Anywhere {
            return None;
        }
        let imported = self.imported(name, at, file.imports);
        let (is_imported, mut found) = match imported {
            Some(Found::Functions(found)) => (true, found),
            Some(Found::Library) => (true, Vec::new()),
            Some(Found::Free) => return Some(UseTarget::Outside),
            Some(Found::Unknown) => return None,
            None => (false, Vec::new()),
        };
        let is_open = self.is_open(at, file.imports);
        let is_library = is_imported && found.is_empty();
        found.extend(self.beside(name, file.index));
        let is_clear = match rule {
            PlainNames::Anywhere => false,
            PlainNames::ByImport => is_imported,
            PlainNames::OnlyByImport => is_imported || !is_open,
            PlainNames::Overloaded => {
                let takes = |it: &usize| self.declarations[*it].takes(named.name.arguments);
                found.retain(takes);
                (is_library || !found.is_empty()) && !is_open
            }
        };
        is_clear.then(|| targets(&found))
    }

    /// A name in this module. `None` if nobody can tell.
    fn in_module_of(
        &self,
        name: &str,
        path: Option<usize>,
        file: &NamesOfFile<'_>,
    ) -> Option<UseTarget> {
        target_of(self.in_path(name, &file.paths[path?], file.imports))
    }

    /// Those of the methods that take the arguments of the call.
    fn fitting(&self, named: &NamedUse, methods: Vec<usize>) -> UseTarget {
        if methods.is_empty() {
            return UseTarget::Unknown;
        }
        let fits = |function: &&usize| self.declarations[**function].takes(named.name.arguments);
        let mut fitting: Vec<u32> = methods.iter().filter(fits).map(|it| *it as u32).collect();
        if fitting.is_empty() {
            fitting = methods.iter().map(|it| *it as u32).collect();
        }
        UseTarget::Declarations(fitting)
    }
}

/// `None` if nobody can tell.
fn target_of(found: Found) -> Option<UseTarget> {
    match found {
        Found::Functions(found) => Some(targets(&found)),
        Found::Library => Some(targets(&[])),
        Found::Free => Some(UseTarget::Outside),
        Found::Unknown => None,
    }
}

fn targets<'a>(functions: impl IntoIterator<Item = &'a usize>) -> UseTarget {
    let functions = functions.into_iter();
    UseTarget::Declarations(functions.map(|it| *it as u32).collect())
}
