//! The imports of a project as a graph of places, for the search of paths.

use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::rules::support::{edge_is_resolved, path_excluded};
use crate::rules::test_paths::InTestCode;
use archmonitor_plugin_api::PackageId;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

const C_SOURCES: &[&str] = &["c", "cc", "cpp", "cxx"];
const HEADER_DIRECTORIES: &[&str] = &["include", "inc", "public"];
const SOURCE_DIRECTORIES: &[&str] = &["src", "source", "lib", "private"];

/// Where a path goes on.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Place<'a> {
    File(&'a Path),
    /// Any file of the package.
    Package(PackageId),
}

/// One import, with what every search needs to know about it.
pub(super) struct Import<'a> {
    pub(super) edge: &'a ResolvedEdge,
    /// The package with the import, and the one it leads to. Packages that languages
    /// share count as one.
    pub(super) from: PackageId,
    pub(super) to: PackageId,
    pub(super) in_test: bool,
    /// Whether a comment accepts it.
    pub(super) is_accepted: bool,
    /// The places where a path goes on after it.
    pub(super) targets: Vec<usize>,
}

/// The imports of the project. Files that the rule excludes have none.
pub(super) struct Imports<'a> {
    pub(super) rule_id: &'a str,
    pub(super) graph: &'a ArchGraph,
    pub(super) policies: &'a PolicyIndex,
    pub(super) all: Vec<Import<'a>>,
    /// The number of each place.
    places: HashMap<Place<'a>, usize>,
    /// The imports in each place, as indexes of `all`.
    pub(super) at: Vec<Vec<usize>>,
}

impl<'a> Imports<'a> {
    pub(super) fn new(rule_id: &'a str, graph: &'a ArchGraph, policies: &'a PolicyIndex) -> Self {
        let mut imports = Self {
            rule_id,
            graph,
            policies,
            all: Vec::new(),
            places: HashMap::new(),
            at: Vec::new(),
        };
        let hidden = HiddenFiles::new(graph, policies);
        for edge in graph.edges.iter().filter(|edge| is_use(graph, edge)) {
            if imports.is_excluded(&edge.from_package, &edge.from_file) {
                continue;
            }
            let index = imports.all.len();
            let import = imports.import(edge, &hidden);
            imports.all.push(import);
            for place in imports.places_of(&edge.from_package, &edge.from_file) {
                imports.at[place].push(index);
            }
        }
        imports
    }

    fn import(&mut self, edge: &'a ResolvedEdge, hidden: &HiddenFiles<'a>) -> Import<'a> {
        let package = self.graph.packages.get(&edge.to_package);
        // A path that enters such a package may go on from any of its files.
        let whole = &self.graph.whole_package_languages;
        let is_whole = package.is_some_and(|package| whole.contains(&package.language));
        let to = self.graph.shared_id(&edge.to_package);
        let mut targets = Vec::new();
        match &edge.to_file {
            Some(file) if !is_whole => {
                targets.push(self.number(Place::File(file)));
                for file in hidden.behind(edge, file) {
                    targets.push(self.number(Place::File(file)));
                }
            }
            _ => targets.push(self.number(Place::Package(to.clone()))),
        }
        Import {
            edge,
            from: self.graph.shared_id(&edge.from_package),
            to,
            in_test: edge.is_in_test_code(self.graph, self.policies),
            is_accepted: self.is_accepted(&edge.from_file, edge.line),
            targets,
        }
    }

    /// The places that a path may have entered to get to an import in this file.
    pub(super) fn places_of(&mut self, package: &PackageId, file: &'a Path) -> [usize; 2] {
        let package = self.graph.shared_id(package);
        [Place::File(file), Place::Package(package)].map(|place| self.number(place))
    }

    fn number(&mut self, place: Place<'a>) -> usize {
        let next = self.places.len();
        let number = *self.places.entry(place).or_insert(next);
        if number == next {
            self.at.push(Vec::new());
        }
        number
    }

    /// Whether a comment accepts the import on this line.
    pub(super) fn is_accepted(&self, file: &Path, line: u32) -> bool {
        let place = (file.to_path_buf(), line);
        self.graph.accepted_paths.contains(&place)
    }

    /// Whether the `exclude` of the rule names the file, or its directory. Its imports
    /// are accepted then, so no path goes through them.
    pub(super) fn is_excluded(&self, package: &PackageId, file: &Path) -> bool {
        let package = self.graph.packages.get(package);
        let policy = package.map(|item| self.policies.for_package(item));
        let rule = policy.as_ref().and_then(|it| it.rule(self.rule_id));
        rule.is_some_and(|rule| path_excluded(file, &rule.params.exclude))
    }
}

/// Whether an edge stands for code that uses other code of the project.
fn is_use(graph: &ArchGraph, edge: &ResolvedEdge) -> bool {
    let from = graph.packages.get(&edge.from_package);
    edge_is_resolved(graph, &edge.to_package)
        && from.is_some_and(|from| !edge.is_rust_mod_declaration(from))
}

/// Files that an import brings in without naming them.
struct HiddenFiles<'a> {
    /// The `__init__.py` of each Python package, by its directory.
    inits: HashMap<&'a Path, &'a Path>,
    /// The C and C++ sources that implement each header.
    sources: HashMap<&'a Path, HashSet<&'a Path>>,
}

impl<'a> HiddenFiles<'a> {
    fn new(graph: &'a ArchGraph, policies: &PolicyIndex) -> Self {
        let paths = graph.packages.values().flat_map(|package| &package.files);
        let inits = paths.filter(|path| path.file_name() == Some(OsStr::new("__init__.py")));
        let mut sources: HashMap<_, HashSet<_>> = HashMap::new();
        for edge in &graph.edges {
            let Some(header) = &edge.to_file else {
                continue;
            };
            let extension = edge.from_file.extension().and_then(OsStr::to_str);
            let is_source = extension.is_some_and(|it| C_SOURCES.contains(&it));
            if is_source && implements(&edge.from_file, header) {
                let sources = sources.entry(header.as_path()).or_default();
                sources.insert(edge.from_file.as_path());
            }
        }
        // Python does not run what stands in a source root itself.
        let roots = policies.config().raw.roots.iter();
        let mut roots: HashSet<PathBuf> = roots.map(|root| plain(Path::new(root))).collect();
        roots.insert(PathBuf::new());
        let inits = inits.filter(|path| path.parent().is_some_and(|it| !roots.contains(it)));
        Self {
            inits: inits
                .filter_map(|path| Some((path.parent()?, path.as_path())))
                .collect(),
            sources,
        }
    }

    /// What else runs, or is linked, because `edge` leads to `file`.
    fn behind(&self, edge: &ResolvedEdge, file: &Path) -> Vec<&'a Path> {
        let sources = self.sources.get(file).into_iter().flatten().copied();
        let mut files: Vec<_> = sources.filter(|path| *path != edge.from_file).collect();
        files.sort();
        if file.extension() == Some(OsStr::new("py")) {
            // Python runs the packages around a module first. Those around the
            // importing file have run already, whatever it imports.
            let around = file.ancestors().skip(1);
            let new = around.take_while(|directory| !edge.from_file.starts_with(directory));
            let inits = new.filter_map(|directory| self.inits.get(directory).copied());
            files.extend(inits.filter(|init| *init != file));
        }
        files
    }
}

/// Whether a C or C++ source has the name of the header, and stands beside it or in the
/// `src` beside its `include`. Another one of that name belongs to something else.
fn implements(source: &Path, header: &Path) -> bool {
    if source.file_stem() != header.file_stem() {
        return false;
    }
    let is_named = |directory: &Path, names: &[&str]| {
        let name = directory.file_name().and_then(OsStr::to_str);
        name.is_some_and(|name| names.contains(&name))
    };
    let mut above_header = header.ancestors().skip(1);
    let library = above_header.find(|directory| is_named(directory, HEADER_DIRECTORIES));
    let library = library.and_then(Path::parent);
    let mut above_source = source.ancestors().skip(1);
    source.parent() == header.parent()
        || library.is_some_and(|library| {
            above_source.any(|directory| {
                is_named(directory, SOURCE_DIRECTORIES) && directory.parent() == Some(library)
            })
        })
}

/// `src` for `./src`.
fn plain(path: &Path) -> PathBuf {
    let parts = path.components();
    parts.filter(|part| *part != Component::CurDir).collect()
}
