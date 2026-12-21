//! Turn pending declarations into facts once every file is known.

use crate::collect::{Import, Pending, PendingFile};
use crate::methods::{satisfies, EmbeddedType, Method, MethodSets, TypeKey, TypeShape};
use crate::modules::{ImportTarget, Modules};
use crate::packages::package_id;
use crate::syntax::TypeRef;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, ImplementationFact, LanguageFacts, TypeFact, UnresolvedDependency,
};
use std::collections::{BTreeSet, HashMap};

pub(crate) fn resolve(cx: &ExtractContext, pending: Pending, facts: &mut LanguageFacts) {
    let modules = Modules::load(&cx.project_root, &cx.files);
    let Pending {
        packages,
        clauses,
        mut files,
    } = pending;
    let resolver = ImportResolver {
        modules: &modules,
        clauses: &clauses,
    };
    for file in &files {
        resolver.add_imports(file, facts);
    }
    let shapes = resolver.shapes(&files);
    let sets = MethodSets { shapes: &shapes };
    mark_contracts(&mut files, &sets);
    add_implementations(&files, &sets, facts);
    add_constructors(&mut files, facts);
    for file in files {
        facts.types.extend(file.types.into_iter().map(|(ty, _)| ty));
    }
    facts.packages = packages.into_facts();
}

struct ImportResolver<'a> {
    modules: &'a Modules,
    /// Packages that hold Go files, with the name in their package clause.
    clauses: &'a HashMap<String, String>,
}

impl ImportResolver<'_> {
    fn add_imports(&self, file: &PendingFile, facts: &mut LanguageFacts) {
        for import in &file.imports {
            let target = self.modules.resolve(&import.path);
            match target {
                ImportTarget::Directory(dir) if self.clauses.contains_key(&dir) => {
                    facts.edges.push(EdgeFact {
                        from_package: package_id(&file.package),
                        from_file: file.path.clone(),
                        to_package: package_id(&dir),
                        to_file: None,
                        line: import.line,
                        raw_target: import.path.clone(),
                    });
                }
                // `import "C"` turns on cgo.
                _ if import.path == "C" => {}
                other => facts.unresolved.push(UnresolvedDependency {
                    from_package: Some(package_id(&file.package)),
                    from_file: file.path.clone(),
                    line: import.line,
                    target: import.path.clone(),
                    external: matches!(other, ImportTarget::External),
                }),
            }
        }
    }

    fn shapes(&self, files: &[PendingFile]) -> HashMap<TypeKey, TypeShape> {
        let mut shapes: HashMap<TypeKey, TypeShape> = HashMap::new();
        for file in files {
            for (ty, shape) in file.types.iter().filter(|(ty, _)| !ty.is_nested) {
                let entry = shapes.entry(file.key(&ty.name)).or_default();
                entry.methods.extend(shape.methods.iter().cloned());
                let embedded = shape.embedded.iter();
                let known = embedded.filter_map(|item| self.known_type(file, item));
                entry.embedded.extend(known);
            }
            for (receiver, method) in &file.methods {
                let entry = shapes.entry(file.key(receiver)).or_default();
                entry.methods.insert(method.clone());
            }
        }
        shapes
    }

    fn known_type(&self, file: &PendingFile, item: &EmbeddedType) -> Option<EmbeddedType> {
        match item {
            EmbeddedType::Written(ty) => self.project_type(file, ty).map(EmbeddedType::Project),
            EmbeddedType::Project(_) => Some(item.clone()),
        }
    }

    fn project_type(&self, file: &PendingFile, ty: &TypeRef) -> Option<TypeKey> {
        let Some(qualifier) = &ty.qualifier else {
            return Some(file.key(&ty.name));
        };
        file.imports.iter().find_map(|import| {
            let dir = self.imported_as(import, qualifier)?;
            Some((dir, ty.name.clone()))
        })
    }

    /// The package of `import`, when code refers to it as `name`.
    fn imported_as(&self, import: &Import, name: &str) -> Option<String> {
        let ImportTarget::Directory(dir) = self.modules.resolve(&import.path) else {
            return None;
        };
        let clause = self.clauses.get(&dir)?;
        let local = import.alias.as_ref().unwrap_or(clause);
        (local == name).then_some(dir)
    }
}

/// An interface without known methods, such as `any` or a constraint, asks
/// nothing of its implementers, so it is not a contract.
fn mark_contracts(files: &mut [PendingFile], sets: &MethodSets<'_>) {
    for file in files {
        let package = file.package.clone();
        for (ty, _) in file.types.iter_mut() {
            ty.is_contract = !ty.is_concrete
                && !ty.is_nested
                && !sets.of(&(package.clone(), ty.name.clone())).is_empty();
        }
    }
}

struct Candidate<'a> {
    ty: &'a TypeFact,
    package: &'a str,
    methods: BTreeSet<Method>,
}

fn add_implementations(files: &[PendingFile], sets: &MethodSets<'_>, facts: &mut LanguageFacts) {
    let candidates: Vec<Candidate<'_>> = files
        .iter()
        .flat_map(|file| file.types.iter().map(move |(ty, _)| (file, ty)))
        .filter(|(_, ty)| !ty.is_nested)
        .map(|(file, ty)| Candidate {
            ty,
            package: &file.package,
            methods: sets.of(&file.key(&ty.name)),
        })
        .filter(|item| !item.methods.is_empty())
        .collect();
    for contract in candidates.iter().filter(|item| item.ty.is_contract) {
        let implementors = candidates.iter().filter(|item| {
            item.ty.is_concrete
                && satisfies(
                    &item.methods,
                    &contract.methods,
                    item.package == contract.package,
                )
        });
        facts
            .implementations
            .extend(implementors.map(|item| ImplementationFact {
                implementor: item.ty.id.clone(),
                contract: contract.ty.id.clone(),
                file: item.ty.file.clone(),
                line: item.ty.line,
            }));
    }
}

fn add_constructors(files: &mut [PendingFile], facts: &mut LanguageFacts) {
    let ids: HashMap<TypeKey, _> = files
        .iter()
        .flat_map(|file| file.types.iter().map(|(ty, _)| (file.key(&ty.name), ty)))
        .filter(|(_, ty)| !ty.is_nested)
        .map(|(key, ty)| (key, ty.id.clone()))
        .collect();
    for file in files {
        for constructor in std::mem::take(&mut file.constructors) {
            if let Some(id) = ids.get(&file.key(&constructor.type_name)) {
                let fact = constructor.into_fact(id.clone(), file.path.clone());
                facts.injections.push(fact);
            }
        }
    }
}
