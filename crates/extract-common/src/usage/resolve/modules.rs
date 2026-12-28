//! The functions that the modules of a project have.

use super::Project;
use crate::usage::modules::{Import, Imported, ModuleNames, ModulePath, ModuleRead, ScopedImport};
use std::collections::{HashMap, HashSet};

/// What a name in a module stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    Functions(Vec<usize>),
    /// Some function outside of all types.
    Free,
    /// Something of a library.
    Library,
    Unknown,
}

/// The modules of the project.
#[derive(Default)]
pub(super) struct Modules {
    all: Vec<ModuleRead>,
    names: ModuleNames,
    /// The modules that may have a name for something else than a function of theirs.
    with_others: HashMap<String, Vec<usize>>,
    /// The modules that have more names than they show, by each part of their own.
    with_more: HashMap<String, Vec<usize>>,
    /// Those of them that may have any name.
    roots_with_more: Vec<usize>,
    /// The module of each function outside of all types.
    pub(super) of_functions: HashMap<usize, Vec<String>>,
}

impl Modules {
    pub(super) fn add(&mut self, module: ModuleRead, root: Option<&str>) {
        let number = self.all.len();
        let others: HashSet<&String> = module.others.iter().collect();
        for name in others {
            self.with_others
                .entry(name.clone())
                .or_default()
                .push(number);
        }
        if module.has_more {
            let parts: HashSet<&String> = module.path.iter().collect();
            for part in parts {
                self.with_more.entry(part.clone()).or_default().push(number);
            }
            if root.is_some() && module.path.last().map(String::as_str) == root {
                self.roots_with_more.push(number);
            }
        }
        self.names.parts.extend(module.path.iter().cloned());
        self.names.paths.insert(module.path.clone());
        self.all.push(module);
    }
}

impl Project {
    /// What a name in a module stands for.
    fn in_module(&self, name: &str, module: &[String], is_ours: bool) -> Found {
        let rules = &self.traits.modules;
        if module.is_empty() || self.is_unclear(name, module) {
            return Found::Unknown;
        }
        let functions = self.free.get(name).into_iter().flatten().copied();
        let functions = functions.filter(|function| {
            let own = self.modules.of_functions.get(function);
            own.is_some_and(|own| (rules.is_named)(own, module))
        });
        let functions: Vec<usize> = functions.collect();
        if !functions.is_empty() {
            Found::Functions(functions)
        } else if !is_ours && self.is_library(module) {
            Found::Library
        } else {
            Found::Unknown
        }
    }

    /// Whether the path is one of a library. Code in another language may have it, too.
    fn is_library(&self, module: &[String]) -> bool {
        !self.has_peers && (self.traits.modules.is_library)(&self.modules.names, module)
    }

    /// Whether something on the way to a name in a module may lead to another module.
    fn is_unclear(&self, name: &str, module: &[String]) -> bool {
        let rules = &self.traits.modules;
        rules.has_reexports
            && (1..=module.len()).any(|end| {
                let next = module.get(end).map_or(name, String::as_str);
                let others = self.modules.with_others.get(next);
                let more = self.modules.with_more.get(&module[end - 1]);
                let named = others.into_iter().chain(more).flatten();
                let mut unclear = named.chain(&self.modules.roots_with_more);
                unclear.any(|it| (rules.is_named)(&self.modules.all[*it].path, &module[..end]))
            })
    }

    /// What a name in a module stands for that a file names by its imports.
    pub(super) fn in_path(&self, name: &str, path: &ModulePath, imports: &[ScopedImport]) -> Found {
        let first = path.names.first().filter(|_| !path.is_whole);
        let named = first.map(|first| visible(imports, first, path.at));
        let Some(mut named) = named.map(Iterator::peekable) else {
            return self.in_module(name, &path.names, path.is_whole);
        };
        if named.peek().is_none() {
            return self.in_module(name, &path.names, path.is_whole);
        }
        self.each(named.map(|import| {
            let mut module = import.module.clone();
            match &import.what {
                Imported::Module => {}
                Imported::ItemOrModule(item) => module.push(item.clone()),
                Imported::Item(_) | Imported::Everything => return Found::Unknown,
            }
            module.extend_from_slice(&path.names[1..]);
            match self.in_module(name, &module, import.is_ours) {
                // What is directly in a module is no method.
                Found::Unknown if import.what == Imported::Module && path.names.len() == 1 => {
                    Found::Free
                }
                found => found,
            }
        }))
    }

    /// What a plain name stands for that a file has from an import. `None` without one.
    pub(super) fn imported(
        &self,
        name: &str,
        at: usize,
        imports: &[ScopedImport],
    ) -> Option<Found> {
        let mut named = visible(imports, name, at).peekable();
        named.peek()?;
        Some(self.each(named.map(|import| self.of_import(import))))
    }

    pub(super) fn of_import(&self, import: &Import) -> Found {
        match &import.what {
            Imported::Item(item) | Imported::ItemOrModule(item) => {
                self.in_module(item, &import.module, import.is_ours)
            }
            Imported::Module | Imported::Everything => Found::Unknown,
        }
    }

    /// Whether a place in a file may have any name from the project by an import.
    pub(super) fn is_open(&self, at: usize, imports: &[ScopedImport]) -> bool {
        let mut open = visible(imports, "*", at);
        open.any(|import| import.is_ours || !self.is_library(&import.module))
    }

    /// The functions with this name that a file can use without an import.
    pub(super) fn beside(&self, name: &str, file: usize) -> Vec<usize> {
        let free = self.free.get(name).into_iter().flatten().copied();
        if !self.traits.modules.has_shared_files {
            return free
                .filter(|it| self.declarations[*it].file == file)
                .collect();
        }
        let own = &self.modules.all[self.module_of_file[&file]].path;
        let is_beside = |it: &usize| self.modules.of_functions.get(it) == Some(own);
        free.filter(is_beside).collect()
    }

    /// The same name may come from several imports, such as one in a `try` and another one in
    /// its `except`.
    fn each(&self, all: impl Iterator<Item = Found>) -> Found {
        let mut functions = Vec::new();
        let mut is_free = false;
        for found in all {
            match found {
                Found::Functions(more) => functions.extend(more),
                Found::Free => is_free = true,
                Found::Library => {}
                Found::Unknown => return Found::Unknown,
            }
        }
        match functions.is_empty() {
            _ if is_free => Found::Free,
            true => Found::Library,
            false => Found::Functions(functions),
        }
    }
}

/// The imports that give a place in a file this name.
fn visible<'a>(
    imports: &'a [ScopedImport],
    name: &'a str,
    at: usize,
) -> impl Iterator<Item = &'a Import> {
    let named = imports.iter().filter(move |it| it.import.name == name);
    named
        .filter(move |it| it.scope.contains(&at))
        .map(|it| &it.import)
}
