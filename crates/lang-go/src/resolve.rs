//! Turn pending declarations into facts once every file is known.

mod interfaces;
use crate::collect::{Import, Pending, PendingFile, PLAIN_TYPES};
use crate::methods::{library_methods, EmbeddedType, Method, MethodSets, TypeShape};
use crate::modules::{ImportTarget, Modules, PackageSites};
use crate::packages::package_id;
use crate::signatures::{Alias, Identities};
use crate::syntax::{TypeKey, TypeRef};
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, ImplementationFact, LanguageFacts, LinkUse, Site, SourceLinks,
    TypeFact, UnresolvedDependency,
};
use extract_common::{DataTypes, PlainTypes};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A collaborator in Go is one name, so there are no types inside it to look at.
static SINGLE_NAMES: PlainTypes = PlainTypes {
    values: &[],
    wrappers: &[],
};

pub(crate) fn resolve(
    cx: &ExtractContext,
    pending: Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let modules = Modules::load(&cx.project_root, &cx.files);
    let Pending {
        packages,
        clauses,
        mut files,
        mut aliases,
        ..
    } = pending;
    let resolver = ImportResolver { clauses: &clauses };
    let packages_by_site = PackageSites::new(&files);
    for file in &mut files {
        resolver.add_imports(file, facts, &modules, &packages_by_site, links);
    }
    interfaces::record(&resolver, &files, facts);
    let mut types = links.map(|links| {
        let sites = files
            .iter()
            .flat_map(|file| file.types.iter().map(move |ty| (file, ty)))
            .filter(|(_, ty)| !ty.fact.is_nested)
            .map(|(file, ty)| (file.key(&ty.fact.name), ty.site.clone()));
        let owners: HashMap<_, _> = files.iter().map(|file| (&file.path, file)).collect();
        let local_key =
            |alias: &Alias| resolver.project_type(owners[&alias.site.file], &alias.target);
        Identities::new(sites, &mut aliases, local_key, links)
    });
    let shapes = resolver.shapes(&files, types.as_mut());
    let sets = MethodSets { shapes: &shapes };
    let asserted = resolver.asserted(&files);
    mark_contracts(&mut files, &sets, &asserted);
    add_implementations(&files, &sets, &asserted, facts, links, types.as_ref());
    let sites = add_constructors(&mut files, facts, links);
    let mut data_types = DataTypes::default();
    for ty in files.into_iter().flat_map(|file| file.types) {
        if ty.is_data {
            data_types.declare_at(&ty.fact.name, Vec::new(), ty.site);
        }
        facts.types.push(ty.fact);
    }
    if let Some(types) = types {
        let with_methods = shapes
            .iter()
            .filter_map(|(key, shape)| (!shape.methods.is_empty()).then_some(key));
        types.link_data(&mut data_types, aliases, with_methods);
    }
    data_types.drop_indexed(&SINGLE_NAMES, facts, links, &sites);
    facts.packages = packages.into_facts();
    let paths = facts.packages.iter().filter_map(|package| {
        let dir = package.path.strip_prefix(".").unwrap_or(&package.path);
        Some((package.id.clone(), modules.import_path(dir)?))
    });
    facts.import_paths = paths.collect();
}

struct ImportResolver<'a> {
    /// Packages that hold Go files, with the name in their package clause.
    clauses: &'a HashMap<String, String>,
}

impl ImportResolver<'_> {
    fn add_imports(
        &self,
        file: &mut PendingFile,
        facts: &mut LanguageFacts,
        modules: &Modules,
        packages: &PackageSites,
        links: Option<&dyn SourceLinks>,
    ) {
        for import in &mut file.imports {
            if import.alias.as_deref() == Some("_") {
                facts.go.push(archmonitor_plugin_api::GoFact {
                    package: package_id(&file.package),
                    file: file.path.clone(),
                    line: import.line,
                    site: archmonitor_plugin_api::GoSite::BlankImport {
                        path: import.path.clone(),
                        main: self.clauses.get(&file.package).is_some_and(|c| c == "main"),
                    },
                });
            }
            let target = packages.resolve(import, modules, self.clauses, links);
            match target {
                ImportTarget::Directory(dir) if self.clauses.contains_key(&dir) => {
                    import.target = Some(dir.clone());
                    facts.edges.push(EdgeFact {
                        from_package: package_id(&file.package),
                        from_file: file.path.clone(),
                        to_package: package_id(&dir),
                        to_file: None,
                        line: import.line,
                        raw_target: import.path.clone(),
                        in_test: false,
                        type_only: false,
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
                    in_test: false,
                }),
            }
        }
    }

    fn shapes(
        &self,
        files: &[PendingFile],
        mut types: Option<&mut Identities>,
    ) -> HashMap<TypeKey, TypeShape> {
        let mut shapes: HashMap<TypeKey, TypeShape> = HashMap::new();
        for file in files {
            let project = |ty: &TypeRef| self.project_type(file, ty);
            let mut bind = |method: &Method| {
                let mut bound = method.declared_in(&file.package);
                bound
                    .signature
                    .bind(&file.path, types.as_deref_mut(), project);
                bound
            };
            for ty in file.types.iter().filter(|ty| !ty.fact.is_nested) {
                let entry = shapes.entry(file.key(&ty.fact.name)).or_default();
                let shape = &ty.shape;
                let methods = shape.methods.iter();
                entry.methods.extend(methods.map(&mut bind));
                let embedded = shape.embedded.iter();
                embedded.for_each(|item| self.embed(file, item, entry));
                entry.has_type_set |= shape.has_type_set;
            }
            for (receiver, method) in &file.methods {
                let entry = shapes.entry(file.key(receiver)).or_default();
                entry.methods.insert(bind(method));
            }
        }
        shapes
    }

    /// Add what an embedded type gives to the type around it: the methods of a
    /// project type, those of a library type where they are known, and otherwise
    /// methods that the source does not show.
    fn embed(&self, file: &PendingFile, item: &EmbeddedType, shape: &mut TypeShape) {
        let ty = match item {
            EmbeddedType::Written(ty) => ty,
            EmbeddedType::Project(_) => {
                shape.embedded.push(item.clone());
                return;
            }
        };
        if let Some(key) = self.project_type(file, ty) {
            shape.embedded.push(EmbeddedType::Project(key));
            return;
        }
        let library = ty.qualifier.as_ref().and_then(|name| file.library(name));
        match library.and_then(|path| library_methods(path, &ty.name)) {
            Some(methods) => shape.methods.extend(methods),
            None => shape.embeds_library = true,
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

    /// Asserted interfaces, each with the project types that implement it. A
    /// library type leaves its interface without one.
    fn asserted(&self, files: &[PendingFile]) -> Assertions {
        let mut asserted = Assertions::new();
        let all = files
            .iter()
            .flat_map(|file| file.assertions.iter().map(move |item| (file, item)));
        for (file, item) in all {
            if let Some(interface) = self.project_type(file, &item.interface) {
                let implementor = self.project_type(file, &item.implementor);
                asserted.entry(interface).or_default().extend(implementor);
            }
        }
        asserted
    }

    /// The package of `import`, when code refers to it as `name`.
    fn imported_as(&self, import: &Import, name: &str) -> Option<String> {
        let dir = import.target.as_ref()?;
        let clause = self.clauses.get(dir)?;
        let local = import.alias.as_ref().unwrap_or(clause);
        (local == name).then(|| dir.clone())
    }
}

type Assertions = HashMap<TypeKey, BTreeSet<TypeKey>>;

/// An interface without known methods, such as `any` or a constraint, asks
/// nothing of its implementers, so it is not a contract. Neither is one that the
/// project asserts only for library types, whose implementers are elsewhere.
fn mark_contracts(files: &mut [PendingFile], sets: &MethodSets<'_>, asserted: &Assertions) {
    for file in files {
        let package = file.package.clone();
        for declaration in &mut file.types {
            let ty = &mut declaration.fact;
            let key = (package.clone(), ty.name.clone());
            let is_for_libraries = asserted.get(&key).is_some_and(BTreeSet::is_empty);
            ty.is_contract = !ty.is_concrete
                && !ty.is_nested
                && !is_for_libraries
                && !sets.of(&key).is_empty()
                && !sets.is_constraint(&key);
        }
    }
}

struct Candidate<'a> {
    key: TypeKey,
    ty: &'a TypeFact,
    site: &'a Site,
    targets: Vec<Site>,
    types: Option<&'a Identities<'a>>,
    methods: BTreeSet<Method>,
    embeds_library: bool,
}

impl Candidate<'_> {
    fn supplies(&self, need: &Method) -> bool {
        if need.signature.is_empty() {
            return self.methods.contains(need);
        }
        self.methods.iter().any(|own| own.fits(need, self.types))
    }

    fn implements(&self, contract: &Candidate<'_>, asserted: Option<&BTreeSet<TypeKey>>) -> bool {
        self.ty.is_concrete
            && (self.targets.contains(contract.site)
                || asserted.is_some_and(|types| types.contains(&self.key))
                || contract.methods.iter().all(|need| self.supplies(need)))
    }

    /// Whether an embedded library type may give this type the methods of
    /// `contract` that it lacks. A library has no unexported method of the
    /// project, and a method of the type hides one of the same name.
    fn may_implement(&self, contract: &Candidate<'_>) -> bool {
        let mut missing = contract
            .methods
            .iter()
            .filter(|needed| !self.supplies(needed));
        self.ty.is_concrete
            && self.embeds_library
            && missing.all(|method| {
                method.declared_in.is_none()
                    && !self.methods.iter().any(|own| own.name == method.name)
            })
    }
}

fn add_implementations(
    files: &[PendingFile],
    sets: &MethodSets<'_>,
    asserted: &Assertions,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
    types: Option<&Identities>,
) {
    let candidates: Vec<Candidate<'_>> = files
        .iter()
        .flat_map(|file| file.types.iter().map(move |ty| (file, ty)))
        .filter(|(_, ty)| !ty.fact.is_nested)
        .map(|(file, ty)| {
            let key = file.key(&ty.fact.name);
            let targets = links
                .filter(|_| ty.fact.is_concrete)
                .map(|links| links.implementation_targets(&ty.site))
                .unwrap_or_default();
            Candidate {
                methods: sets.of(&key),
                embeds_library: sets.embeds_library(&key),
                key,
                ty: &ty.fact,
                site: &ty.site,
                targets,
                types,
            }
        })
        .collect();
    for contract in candidates.iter().filter(|item| item.ty.is_contract) {
        let asserted = asserted.get(&contract.key);
        let known = candidates.iter();
        let mut implementors: Vec<_> = known
            .filter(|item| item.implements(contract, asserted))
            .collect();
        // Whether a library type gives a struct the methods that it lacks is a
        // guess. It is made only for a contract that nothing is known to implement.
        if implementors.is_empty() {
            let guessed = candidates.iter();
            implementors.extend(guessed.filter(|item| item.may_implement(contract)));
        }
        let implementors = implementors.into_iter();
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

fn add_constructors(
    files: &mut [PendingFile],
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) -> Vec<Vec<Option<Site>>> {
    let services: HashSet<_> = files
        .iter()
        .flat_map(|file| &file.types)
        .filter(|ty| links.is_some() && !ty.is_data)
        .map(|ty| ty.site.clone())
        .collect();

    let mut sites = Vec::new();
    let ids: HashMap<TypeKey, _> = files
        .iter()
        .flat_map(|file| {
            file.types
                .iter()
                .map(|ty| (file.key(&ty.fact.name), &ty.fact))
        })
        .filter(|(_, ty)| !ty.is_nested)
        .map(|(key, ty)| (key, ty.id.clone()))
        .collect();
    // A package alias can make a project service look like time.Time.
    let keep = |(label, site): &(String, Option<Site>)| {
        if !PLAIN_TYPES.contains(&label.as_str()) {
            return true;
        }
        let Some((site, links)) = site.as_ref().zip(links) else {
            return false;
        };
        let name = label.rsplit('.').next().unwrap_or(label);
        let bytes = site.bytes.end - name.len()..site.bytes.end;
        links
            .reference(&Site::new(&site.file, bytes), LinkUse::Injection, false)
            .is_some_and(|target| services.contains(&target))
    };
    for file in files {
        for mut constructor in std::mem::take(&mut file.constructors) {
            if let Some(id) = ids.get(&file.key(&constructor.type_name)) {
                constructor.collaborators.retain(&keep);
                let (fact, labels) = constructor.into_fact(id.clone(), file.path.clone());
                sites.push(labels);
                facts.injections.push(fact);
            }
        }
    }
    sites
}
