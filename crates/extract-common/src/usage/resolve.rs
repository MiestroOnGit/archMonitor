//! From the names in all files of a language to the functions that they stand for.

mod expressions;
mod modules;
mod overrides;
mod targets;

use super::declared::Overrides;
use super::file_facts::{Expression, Field, FileFacts, FunctionRead};
use super::names::Written;
use super::read::read_file;
use super::read_files;
use super::syntax::{Traits, UsageSyntax};
use super::types::{Prototype, Ty, Types};
use archmonitor_plugin_api::{FunctionDeclaration, SourceFile, UsageFacts};
use modules::Modules;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

/// The functions of a language, and what the names in its files stand for.
pub fn usage_of(syntax: &impl UsageSyntax, files: &[SourceFile]) -> UsageFacts {
    let mut read = read_files(files, &syntax.language(), |index, file| {
        read_file(syntax, index, file)
    });
    let traits = syntax.traits();
    let elsewhere = syntax.names_elsewhere(files, &names_in(&read));
    let mut unclear = peer_types(traits.peers, files);
    unclear.extend(elsewhere.iter().cloned());
    let mut project = Project::new(traits, &mut read, unclear);
    for declaration in &mut project.declarations {
        declaration.is_entry_point |= elsewhere.contains(&declaration.name);
    }
    let mut languages = files.iter().map(|file| file.language.as_str());
    project.has_peers = languages.any(|language| traits.peers.contains(&language));
    project.read_fields(&read);
    let uses = read.into_par_iter().map(|file| {
        let index = file.index;
        (index, project.uses(file))
    });
    let uses = uses.collect();
    UsageFacts {
        uses,
        declarations: project.link(),
    }
}

/// The names of the functions, and of the types that the files name and do not declare.
fn names_in(files: &[FileFacts]) -> HashSet<&str> {
    let declared = files.iter().flat_map(|file| &file.types);
    let declared: HashSet<&str> = declared.map(|ty| ty.name.as_str()).collect();
    let written = files.iter().flat_map(|file| {
        let expressions = file.expressions.iter().filter_map(|it| match it {
            Expression::Of(written, _) => Some(written),
            _ => None,
        });
        expressions.chain(file.functions.iter().map(|it| &it.returns))
    });
    let types = written.flat_map(|written| match written {
        Written::Named { name, inner } => std::slice::from_ref(name).iter().chain(inner),
        _ => [].iter().chain(&[]),
    });
    let types = types
        .map(String::as_str)
        .filter(|name| !declared.contains(name));
    let functions = files.iter().flat_map(|file| &file.functions);
    let functions = functions.map(|it| it.declaration.name.as_str());
    functions.chain(types).collect()
}

/// The names of the types in the files of languages that share their code with this one.
fn peer_types(peers: &[&str], files: &[SourceFile]) -> HashSet<String> {
    const KEYWORDS: &[&str] = &["class", "enum", "interface", "record", "struct", "type"];
    let is_peer = |file: &&SourceFile| peers.contains(&file.language.as_str());
    let names = files.par_iter().filter(is_peer).flat_map_iter(|file| {
        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let words = file.contents.split(move |ch| !is_word(ch));
        let mut after_keyword = false;
        words.filter_map(move |word| {
            let is_type = after_keyword && !word.is_empty();
            after_keyword = KEYWORDS.contains(&word) || after_keyword && word.is_empty();
            is_type.then(|| word.to_string())
        })
    });
    names.collect()
}

struct Project {
    traits: Traits,
    /// Whether there is code in a language that shares its functions with this one.
    has_peers: bool,
    types: Types,
    /// The functions outside of all types, by name.
    free: HashMap<String, Vec<usize>>,
    declarations: Vec<FunctionDeclaration>,
    modules: Modules,
    /// The number of the module of each file.
    module_of_file: HashMap<usize, usize>,
    overrides: Vec<Overrides>,
    member_of: Vec<Option<String>>,
    returns: Vec<Ty>,
}

impl Project {
    /// `unclear` are the names of types that may stand for any type.
    fn new(traits: Traits, files: &mut [FileFacts], unclear: HashSet<String>) -> Self {
        let mut project = Self {
            traits,
            has_peers: false,
            types: Types::default(),
            free: HashMap::new(),
            declarations: Vec::new(),
            modules: Modules::default(),
            module_of_file: HashMap::new(),
            overrides: Vec::new(),
            member_of: Vec::new(),
            returns: Vec::new(),
        };
        for ty in files.iter_mut().flat_map(|file| file.types.drain(..)) {
            project.types.add(ty);
        }
        project.types.add_unclear(unclear);
        project.types.link();
        for (number, file) in files.iter_mut().enumerate() {
            project.module_of_file.insert(file.index, number);
            let module = std::mem::take(&mut file.module);
            project.modules.add(module, traits.modules.root);
        }
        for module in files.iter_mut().flat_map(|it| it.inner_modules.drain(..)) {
            project.modules.add(module, traits.modules.root);
        }
        let functions = files.iter_mut().flat_map(|file| file.functions.drain(..));
        for function in functions {
            project.add_function(function);
        }
        project
    }

    fn add_function(&mut self, function: FunctionRead) {
        let owner = function.member_of.filter(|owner| self.types.has(owner));
        let name = function.declaration.name.clone();
        let around: Vec<String> = owner.iter().cloned().collect();
        let returns = self.written(&function.returns, &around);
        let number = self.declarations.len();
        if function.is_prototype {
            let prototype = Prototype {
                returns,
                overrides: function.overrides,
                is_entry_point: function.declaration.is_entry_point,
            };
            if let Some(owner) = owner {
                self.types.add_prototype(&owner, name, prototype);
            }
            return;
        }
        match &owner {
            Some(owner) => self.types.add_method(owner, name, number),
            None => {
                self.free.entry(name).or_default().push(number);
                self.modules.of_functions.insert(number, function.module);
            }
        }
        let is_free = owner.is_none() || function.is_extension;
        self.declarations.push(FunctionDeclaration {
            fits_outside_types: is_free,
            ..function.declaration
        });
        self.overrides.push(function.overrides);
        self.member_of.push(owner);
        self.returns.push(returns);
    }

    /// Learn the types of the fields. One without a type may get its value from one that has
    /// a type, so those come first.
    fn read_fields(&mut self, files: &[FileFacts]) {
        for has_type in [true, false] {
            let found = files.par_iter();
            let found: Vec<_> = found.map(|file| self.fields_of(file, has_type)).collect();
            for (field, ty) in found.into_iter().flatten() {
                self.types.add_field(&field.owner, &field.name, ty);
            }
        }
    }

    fn fields_of<'a>(&self, file: &'a FileFacts, has_type: bool) -> Vec<(&'a Field, Ty)> {
        let is_wanted = |field: &&Field| {
            let expression = &file.expressions[field.expression];
            matches!(expression, Expression::Of(..)) == has_type
        };
        let mut fields = file.fields.iter().filter(is_wanted).peekable();
        if fields.peek().is_none() {
            return Vec::new();
        }
        let types = self.expressions(file);
        let fields = fields.map(|field| (field, types[field.expression].clone()));
        fields.collect()
    }
}
