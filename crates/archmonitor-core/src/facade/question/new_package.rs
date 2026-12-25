//! Name a package that does not exist yet as its language would, from its place
//! among those that do.

use crate::graph::{ArchGraph, GraphPackage};
use archmonitor_plugin_api::{slash_path, LanguageId, PackageId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Languages whose code declares the package name. The others take it from the path.
const DOTTED: &[&str] = &["java", "kotlin", "csharp"];

/// Files that stand for the module of their directory.
const MODULE_FILES: &[&str] = &["mod.rs", "lib.rs", "main.rs"];

/// The package at `place`, which is a directory, or a file in Rust. None if only a
/// plugin knows how its language names it.
pub(super) fn package_at(
    graph: &ArchGraph,
    place: &Path,
    language: LanguageId,
) -> Option<GraphPackage> {
    let packages = graph.packages.values();
    let packages: Vec<_> = packages.filter(|it| it.language == language).collect();
    if language.as_str() != "rust" {
        // Whatever the language calls it, a new file here belongs to the same package.
        let files_here = |package: &&&GraphPackage| {
            let files = package.files.iter();
            files.filter(|file| directory_of(file) == place).count()
        };
        let relatives = Relatives::new(&packages);
        let here = packages.iter().filter(|it| files_here(it) > 0);
        let best = here.max_by_key(|it| (relatives.of(&it.name), files_here(it)));
        if let Some(package) = best {
            return Some((*package).clone());
        }
    }
    let name = match language.as_str() {
        "rust" => module_name(&packages, &module_path(place)),
        id if DOTTED.contains(&id) => dotted_name(&packages, place),
        _ => {
            let mut packages = packages.iter();
            if packages.any(|package| package.name != slash_path(&package.path)) {
                return None;
            }
            Some(slash_path(place))
        }
    };
    let name = name.unwrap_or_else(|| slash_path(place));
    let id = PackageId::new(&language, &name);
    if let Some(package) = graph.packages.get(&id) {
        return Some(package.clone());
    }
    let parent = packages.iter().filter(|it| contains(it, &name));
    let parent = parent.max_by_key(|package| package.name.len());
    Some(GraphPackage {
        id,
        parent: parent.map(|package| package.id.clone()),
        name,
        language,
        path: place.to_path_buf(),
        children: Vec::new(),
        files: Vec::new(),
    })
}

/// The directory of a file. The project root is `.`, as in the graph.
pub(super) fn directory_of(file: &Path) -> &Path {
    let directory = file.parent().filter(|it| !it.as_os_str().is_empty());
    directory.unwrap_or(Path::new("."))
}

fn contains(package: &GraphPackage, name: &str) -> bool {
    let below = name.strip_prefix(package.name.as_str());
    package.name == "." || below.is_some_and(|below| below.starts_with(['/', '.', ':']))
}

/// How many files have a package name that starts alike. A file can declare a name of
/// a library, such as `Microsoft.Extensions`, to add to it.
struct Relatives<'a>(BTreeMap<&'a str, usize>);

impl<'a> Relatives<'a> {
    fn new(packages: &[&'a GraphPackage]) -> Self {
        let mut files = BTreeMap::new();
        for package in packages {
            *files.entry(first_part(&package.name)).or_default() += package.files.len();
        }
        Self(files)
    }

    fn of(&self, name: &str) -> usize {
        self.0.get(first_part(name)).copied().unwrap_or(0)
    }
}

fn first_part(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// Where a directory is among the packages, and how good the evidence for that is.
struct Likeness<'a> {
    /// Whether the code there is in a package at all.
    has_name: bool,
    /// How many parts lead both to the directory and to the package.
    common: usize,
    /// How many files have names that start like this one.
    relatives: usize,
    /// How many parts of a directory are not in the names of the packages below it.
    outside: usize,
    /// What the names have before the parts that the directories have.
    prefix: &'a [&'a str],
    /// How many parts a package shares with its directory.
    shared: usize,
}

/// The name that a package in `directory` would have, if its place relates to its name
/// as those of the other packages do. The directories may leave out a common start.
fn dotted_name(packages: &[&GraphPackage], directory: &Path) -> Option<String> {
    let directory = parts_of(directory);
    let places: Vec<(Vec<String>, Vec<&str>)> = packages
        .iter()
        .flat_map(|package| {
            let files = package.files.iter().filter_map(|file| file.parent());
            let places: BTreeSet<&Path> = files.collect();
            let name = || package.name.split('.').filter(|part| !part.is_empty());
            places
                .into_iter()
                .map(move |place| (parts_of(place), name().collect()))
        })
        .collect();
    let relatives = Relatives::new(packages);
    let likenesses = places.iter().filter_map(|(place, name)| {
        let shared = shared_parts(place, name);
        let outside = place.len() - shared;
        directory.starts_with(&place[..outside]).then(|| Likeness {
            has_name: !name.is_empty(),
            common: common_parts(place, &directory),
            relatives: name.first().map_or(0, |first| relatives.of(first)),
            outside,
            prefix: &name[..name.len() - shared],
            shared,
        })
    });
    // Code without a package tells the least, and the closest place most.
    let best = likenesses.max_by_key(|it| (it.has_name, it.common, it.relatives, it.shared));
    let (prefix, outside) = match &best {
        Some(best) => (best.prefix, best.outside),
        None => {
            let root = source_root(&directory)?;
            let prefix = left_out_beside(&places, &directory[..root]);
            (prefix.unwrap_or_default(), root)
        }
    };
    let inside = directory[outside..].iter().map(String::as_str);
    let name: Vec<&str> = prefix.iter().copied().chain(inside).collect();
    (!name.is_empty()).then(|| name.join("."))
}

/// How many parts two directories have in common, from the start.
fn common_parts(left: &[String], right: &[String]) -> usize {
    let pairs = left.iter().zip(right);
    pairs.take_while(|(left, right)| left == right).count()
}

/// How many parts a package has in common with its directory, from the end.
fn shared_parts(place: &[String], name: &[&str]) -> usize {
    let ends = place.iter().rev().zip(name.iter().rev());
    ends.take_while(|(left, right)| left == right).count()
}

/// What the directories leave out in `main/kotlin`, for `root` in `test/kotlin`.
fn left_out_beside<'a>(
    places: &'a [(Vec<String>, Vec<&'a str>)],
    root: &[String],
) -> Option<&'a [&'a str]> {
    let module = |root: &[String]| Some(root[..root.iter().rposition(|it| it == "src")?].to_vec());
    let wanted = module(root)?;
    places.iter().find_map(|(place, name)| {
        let shared = shared_parts(place, name);
        let outside = place.len() - shared;
        let is_beside = shared > 0
            && source_root(place) == Some(outside)
            && module(&place[..outside]).as_ref() == Some(&wanted);
        is_beside.then(|| &name[..name.len() - shared])
    })
}

/// `Acme` and `Shop` of `Acme.Shop`, too, as C# projects are called.
fn parts_of(directory: &Path) -> Vec<String> {
    let path = slash_path(directory);
    let parts = path.split(['/', '.']).filter(|part| !part.is_empty());
    parts.map(str::to_string).collect()
}

/// How many parts of `src/main/java/com/x` lead to the first package.
fn source_root(directory: &[String]) -> Option<usize> {
    let is_root = |part: &String| matches!(part.as_str(), "java" | "kotlin" | "src");
    directory.iter().rposition(is_root).map(|index| index + 1)
}

/// `src/api` for `src/api.rs` and for `src/api/mod.rs`.
fn module_path(file: &Path) -> PathBuf {
    let name = file.file_name().and_then(|name| name.to_str());
    if name.is_some_and(|name| MODULE_FILES.contains(&name)) {
        file.parent().unwrap_or(file).to_path_buf()
    } else if file.extension().is_some_and(|extension| extension == "rs") {
        file.with_extension("")
    } else {
        file.to_path_buf()
    }
}

fn module_name(packages: &[&GraphPackage], module: &Path) -> Option<String> {
    // A file can hold modules of its own, whose names are longer. A library comes
    // before the binary beside it.
    let order = |package: &&&GraphPackage| {
        let depth = package.name.matches("::").count();
        (depth, package.path.ends_with("main.rs"))
    };
    let here = packages
        .iter()
        .filter(|package| module_path(&package.path) == module);
    if let Some(package) = here.min_by_key(order) {
        return Some(package.name.clone());
    }
    let own_name = module.file_name()?.to_str()?;
    let directory = module.parent()?;
    // Integration tests and binaries have no module above them in their directory.
    let mut siblings = packages.iter().filter_map(|package| {
        let path = module_path(&package.path);
        let stem = path.file_name()?.to_str()?;
        let before = package.name.strip_suffix(stem)?;
        let is_sibling = path.parent() == Some(directory);
        let is_whole = before.is_empty() || before.ends_with("::");
        (is_sibling && is_whole).then_some(before)
    });
    if let Some(before) = siblings.next() {
        return Some(format!("{before}{own_name}"));
    }
    let above = module_name(packages, directory)?;
    Some(format!("{above}::{own_name}"))
}
