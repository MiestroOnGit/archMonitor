//! All types and methods of the project, and what a written type stands for.

use super::class_table::{Class, ClassTable, Method, Ty};
use super::declare::{DeclaredMethod, Unit};
use archmonitor_plugin_api::FunctionDeclaration;
use extract_common::usage::Overrides;
use extract_common::JvmPeers;
use std::collections::{HashMap, HashSet};

/// What each object has.
const OBJECT_METHODS: &[&str] = &[
    "clone",
    "equals",
    "getClass",
    "hashCode",
    "notify",
    "notifyAll",
    "toString",
    "wait",
];

/// Types of `java.lang`, which code uses without an import, apart from its numbers and text.
const JAVA_LANG: &[&str] = &[
    "AutoCloseable",
    "Class",
    "ClassLoader",
    "Cloneable",
    "Comparable",
    "Enum",
    "Error",
    "Exception",
    "FunctionalInterface",
    "IllegalArgumentException",
    "IllegalStateException",
    "InterruptedException",
    "Iterable",
    "Math",
    "Module",
    "NullPointerException",
    "Number",
    "Object",
    "Override",
    "Process",
    "ProcessBuilder",
    "Record",
    "Runnable",
    "Runtime",
    "RuntimeException",
    "StackTraceElement",
    "StrictMath",
    "StringBuffer",
    "StringBuilder",
    "System",
    "Thread",
    "ThreadGroup",
    "ThreadLocal",
    "Throwable",
    "UnsupportedOperationException",
    "Void",
];

pub(super) struct Project {
    pub(super) table: ClassTable,
    pub(super) declarations: Vec<FunctionDeclaration>,
    /// What each declaration says about itself.
    overrides: Vec<Overrides>,
    units: Vec<Unit>,
    /// The unit of each file, by the index of the file.
    by_file: HashMap<usize, usize>,
    by_name: HashMap<String, usize>,
    /// The type at a place, by the index of its file and its first byte.
    by_place: HashMap<(usize, usize), usize>,
    /// The names of the type parameters of each type.
    type_parameters: Vec<HashSet<String>>,
    packages: HashSet<String>,
    kotlin: JvmPeers,
}

impl Project {
    pub(super) fn new(units: Vec<Unit>, kotlin: JvmPeers) -> Self {
        let places = units
            .iter()
            .enumerate()
            .map(|(index, unit)| (unit.file, index));
        let mut project = Self {
            table: ClassTable::new(OBJECT_METHODS),
            declarations: Vec::new(),
            overrides: Vec::new(),
            by_file: places.collect(),
            by_name: HashMap::new(),
            by_place: HashMap::new(),
            type_parameters: Vec::new(),
            packages: units.iter().map(|unit| unit.package.clone()).collect(),
            kotlin,
            units: Vec::new(),
        };
        for unit in &units {
            project.add_types(unit);
        }
        // A supertype may be the nested type of another one, so the second round finds more.
        for _ in 0..2 {
            for unit in &units {
                project.add_supers(unit);
            }
            project.table.link();
        }
        for unit in &units {
            project.add_members(unit);
        }
        project.units = units;
        project.table.link_overrides(&mut project.declarations);
        for (declaration, overrides) in project.declarations.iter_mut().zip(&project.overrides) {
            // The supertype with the method is not in the project, which may call it.
            declaration.is_entry_point |= declaration.overrides.is_empty()
                && (*overrides == Overrides::Yes
                    || *overrides == Overrides::Unknown && declaration.fits_outside_types)
                || OBJECT_METHODS.contains(&declaration.name.as_str());
        }
        project
    }

    pub(super) fn unit_of(&self, file: usize) -> Option<&Unit> {
        self.by_file.get(&file).map(|index| &self.units[*index])
    }

    /// The type whose node starts at this byte of the file.
    pub(super) fn type_at(&self, file: usize, start: usize) -> Option<usize> {
        self.by_place.get(&(file, start)).copied()
    }

    /// Two source trees may declare a type of the same name. Code that uses it means one of
    /// them, and the source does not show which, so they count as one type.
    fn add_types(&mut self, unit: &Unit) {
        let mut known: Vec<usize> = Vec::new();
        for ty in &unit.types {
            let outer = ty.outer.map(|outer| known[outer]);
            let existing = self
                .by_name
                .get(&ty.qualified_name)
                .filter(|_| ty.is_member);
            let index = existing.copied().unwrap_or(self.table.classes.len());
            if index == self.table.classes.len() {
                self.table.classes.push(Class {
                    name: ty.qualified_name.clone(),
                    outer,
                    ..Class::default()
                });
                self.type_parameters.push(HashSet::new());
            }
            let parameters = ty.type_parameters.iter().cloned();
            self.type_parameters[index].extend(parameters);
            self.table.classes[index]
                .given
                .extend(ty.given.iter().cloned());
            if ty.is_member {
                self.by_name.insert(ty.qualified_name.clone(), index);
            }
            if let Some(outer) = outer.filter(|_| !ty.name.is_empty()) {
                let nested = &mut self.table.classes[outer].nested;
                nested.insert(ty.name.clone(), index);
            }
            self.by_place.insert((unit.file, ty.start), index);
            known.push(index);
        }
    }

    fn add_supers(&mut self, unit: &Unit) {
        for ty in &unit.types {
            let index = self.by_place[&(unit.file, ty.start)];
            let outer = self.table.classes[index].outer;
            let supers = ty.supers.iter();
            let supers: Vec<Ty> = supers.map(|name| self.resolve(name, unit, outer)).collect();
            self.table.classes[index].supers = supers;
        }
    }

    fn add_members(&mut self, unit: &Unit) {
        for ty in &unit.types {
            let index = self.by_place[&(unit.file, ty.start)];
            for (name, written) in &ty.fields {
                let field = self.resolve(written, unit, Some(index));
                self.table.classes[index].fields.insert(name.clone(), field);
            }
            for method in &ty.methods {
                self.add_method(method, unit, index);
            }
        }
    }

    fn add_method(&mut self, method: &DeclaredMethod, unit: &Unit, class: usize) {
        let resolve = |name: &String| {
            let own = method
                .type_parameters
                .iter()
                .any(|own| own == base_name(name));
            if own {
                Ty::Unknown
            } else {
                self.resolve(name, unit, Some(class))
            }
        };
        let types = Method {
            returns: resolve(&method.returns),
            parameters: match method.is_variadic {
                // An array or single values may stand for the last one.
                true => method
                    .parameters
                    .split_last()
                    .map_or(Vec::new(), |(_, first)| first.iter().map(resolve).collect()),
                false => method.parameters.iter().map(resolve).collect(),
            },
        };
        let count = method.parameters.len() as u32;
        let written = method
            .parameters
            .iter()
            .map(|ty| shown_type(ty).to_string());
        let mut written: Vec<String> = written.collect();
        if let Some(last) = written.last_mut().filter(|_| method.is_variadic) {
            *last = last.trim_end_matches("[]").to_string() + "...";
        }
        let index = self.declarations.len();
        self.declarations.push(FunctionDeclaration {
            owner: Some(self.table.classes[class].name.clone()),
            separator: ".",
            name: method.name.clone(),
            parameters: Some(written),
            arguments: Some(if method.is_variadic {
                (count - 1, u32::MAX)
            } else {
                (count, count)
            }),
            file: unit.file,
            name_start: method.name_start,
            range: method.range.clone(),
            is_entry_point: method.is_entry_point,
            ..FunctionDeclaration::default()
        });
        self.overrides.push(method.overrides.clone());
        self.table.methods.push(types);
        let methods = &mut self.table.classes[class].methods;
        methods.entry(method.name.clone()).or_default().push(index);
    }

    /// The type that `written` names in the type `class` of a file.
    pub(super) fn resolve(&self, written: &str, unit: &Unit, class: Option<usize>) -> Ty {
        if let Some(element) = written.strip_suffix("[]") {
            return Ty::Array(Box::new(self.resolve(element, unit, class)));
        }
        let mut parts = written.split('.');
        let head = parts.next().unwrap_or_default();
        let found = match self.resolve_simple(head, unit, class) {
            Ty::Project(outer) => {
                let nested = parts.try_fold(outer, |outer, name| self.table.nested(outer, name));
                // The nested type may be generated.
                return nested.map_or(Ty::Unknown, Ty::Project);
            }
            found => found,
        };
        if !written.contains('.') {
            return found;
        }
        match self.by_name.get(written) {
            Some(class) => Ty::Project(*class),
            // `java.util.List`, or `Map.Entry` of an imported `Map`.
            None => self.outside(written),
        }
    }

    fn resolve_simple(&self, name: &str, unit: &Unit, class: Option<usize>) -> Ty {
        let around = std::iter::successors(class, |class| self.table.classes[*class].outer);
        for class in around {
            if self.type_parameters[class].contains(name) {
                return Ty::Unknown;
            }
            let own = &self.table.classes[class].name;
            if own.rsplit('.').next() == Some(name) {
                return Ty::Project(class);
            }
            if let Some(nested) = self.table.nested(class, name) {
                return Ty::Project(nested);
            }
        }
        let mut imports = unit.imports.iter();
        let import = imports.find(|it| !it.is_wildcard && it.name.rsplit('.').next() == Some(name));
        if let Some(import) = import {
            let class = self.by_name.get(&import.name);
            return class.map_or_else(|| self.outside(&import.name), |class| Ty::Project(*class));
        }
        let in_package = [unit.package.as_str()].into_iter();
        let wildcards = unit.imports.iter().filter(|it| it.is_wildcard);
        let mut scopes = in_package.chain(wildcards.map(|it| it.name.as_str()));
        let full = |scope: &str| {
            if scope.is_empty() {
                name.to_string()
            } else {
                format!("{scope}.{name}")
            }
        };
        if let Some(class) = scopes
            .clone()
            .find_map(|scope| self.by_name.get(&full(scope)))
        {
            return Ty::Project(*class);
        }
        if scopes
            .clone()
            .any(|scope| self.kotlin.may_declare(&full(scope)))
        {
            return Ty::Unknown;
        }
        match plain_type(name) {
            Some(ty) => ty,
            None if JAVA_LANG.contains(&name) => Ty::Outside,
            // It may be generated, unless a library offers its types to the whole file.
            None if scopes.any(|scope| !self.packages.contains(scope)) => Ty::Outside,
            None => Ty::Unknown,
        }
    }

    /// The type for a full name that no Java file declares.
    fn outside(&self, name: &str) -> Ty {
        let package = name.rsplit_once('.').map_or("", |(package, _)| package);
        if self.packages.contains(package) || self.kotlin.may_declare(name) {
            return Ty::Unknown;
        }
        match package {
            "java.lang" => plain_type(&name["java.lang.".len()..]).unwrap_or(Ty::Outside),
            _ => Ty::Outside,
        }
    }

    /// The type with this full name.
    pub(super) fn named(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }
}

fn plain_type(name: &str) -> Option<Ty> {
    match name {
        "String" => Some(Ty::Text),
        "boolean" | "Boolean" => Some(Ty::Truth),
        "byte" | "short" | "int" | "long" | "float" | "double" | "char" | "Byte" | "Short"
        | "Integer" | "Long" | "Float" | "Double" | "Character" => Some(Ty::Number),
        "void" => Some(Ty::Outside),
        _ => None,
    }
}

fn base_name(written: &str) -> &str {
    written.trim_end_matches("[]")
}

/// The short name, because the full one depends on the imports.
fn shown_type(written: &str) -> &str {
    let is_type = |part: &&str| part.starts_with(|ch: char| ch.is_uppercase());
    let start = written.split('.').position(|part| is_type(&part));
    let dots = written.match_indices('.').map(|(at, _)| at + 1);
    let start = start
        .and_then(|parts| parts.checked_sub(1))
        .and_then(|part| dots.clone().nth(part));
    &written[start.unwrap_or(0)..]
}
