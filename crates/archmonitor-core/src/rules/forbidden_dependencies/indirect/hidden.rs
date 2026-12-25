//! Files that an import brings in without naming them.

use crate::graph::{ArchGraph, ResolvedEdge};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

const C_SOURCES: &[&str] = &["c", "cc", "cpp", "cxx"];
const HEADER_DIRECTORIES: &[&str] = &["include", "includes", "inc", "header", "headers", "public"];
const SOURCE_DIRECTORIES: &[&str] = &["src", "source", "sources", "lib", "private"];

pub(super) struct HiddenFiles<'a> {
    /// The `__init__.py` of each Python package, by its directory.
    inits: HashMap<&'a Path, &'a Path>,
    /// The C and C++ sources that implement each header.
    sources: HashMap<&'a Path, HashSet<&'a Path>>,
}

impl<'a> HiddenFiles<'a> {
    pub(super) fn new(graph: &'a ArchGraph) -> Self {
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
        Self {
            inits: inits
                .filter_map(|path| Some((path.parent()?, path.as_path())))
                .collect(),
            sources,
        }
    }

    /// What else runs, or is linked, because `edge` leads to `file`.
    pub(super) fn behind(&self, edge: &ResolvedEdge, file: &Path) -> Vec<&'a Path> {
        let sources = self.sources.get(file).into_iter().flatten().copied();
        let mut files: Vec<_> = sources.filter(|path| *path != edge.from_file).collect();
        files.sort();
        if file.extension() == Some(OsStr::new("py")) {
            // Python runs the packages around a module first. Those around the
            // importing file have run already, whatever it imports.
            let root = depth_of_root(file, &edge.raw_target);
            let around = file.ancestors().skip(1);
            let new = around
                .take_while(|directory| !edge.from_file.starts_with(directory))
                .filter(|directory| directory.components().count() > root);
            let inits = new.filter_map(|directory| self.inits.get(directory).copied());
            files.extend(inits.filter(|init| *init != file));
        }
        files
    }
}

/// How many directories lead to the one in which Python looked for `import`, where it
/// found `file`. Python does not run what stands in that directory itself. An import
/// of `shared.text` that finds `libs/shared/text.py` looked in `libs`.
fn depth_of_root(file: &Path, import: &str) -> usize {
    let module = file.with_extension("");
    let mut module: Vec<&str> = module
        .components()
        .filter_map(|part| part.as_os_str().to_str())
        .collect();
    if module.last() == Some(&"__init__") {
        module.pop();
    }
    let import: Vec<&str> = import.split('.').filter(|part| !part.is_empty()).collect();
    let is_named = |depth: &usize| {
        let mut both = module[*depth..].iter().zip(&import);
        !import.is_empty() && both.all(|(directory, name)| directory == name)
    };
    let is_whole = |depth: &usize| module.len() - depth == import.len();
    let depths: Vec<usize> = (0..module.len()).filter(is_named).collect();
    let whole = depths.iter().copied().find(is_whole);
    whole.or(depths.first().copied()).unwrap_or(0)
}

/// Whether a C or C++ source has the name of the header, and stands where a library
/// keeps the source for it. Another one of that name belongs to something else.
fn implements(source: &Path, header: &Path) -> bool {
    if source.file_stem() != header.file_stem() {
        return false;
    }
    let (Some(source), Some(header)) = (source.parent(), header.parent()) else {
        return false;
    };
    // The directory of the library, and the one inside that the file stands in.
    let source_places = places(source, SOURCE_DIRECTORIES);
    let header_places = places(header, HEADER_DIRECTORIES);
    source_places.iter().any(|(library, part)| {
        header_places.iter().any(|(other, other_part)| {
            // Without a directory for headers, nothing says that a source deeper inside
            // is not one of another part.
            let is_same_part = if *other == header {
                part.as_os_str().is_empty()
            } else {
                part.ends_with(other_part) || other_part.ends_with(part)
            };
            library == other && is_same_part
        })
    })
}

/// How `directory` can be split into the directory of a library and a part of it:
/// `net` in `core` for `core/include/net`. It can be the library itself, too.
fn places<'a>(directory: &'a Path, names: &[&str]) -> Vec<(&'a Path, &'a Path)> {
    let mut places = vec![(directory, Path::new(""))];
    for above in directory.ancestors() {
        let name = above.file_name().and_then(OsStr::to_str);
        let is_named = name.is_some_and(|name| {
            let mut names = names.iter();
            names.any(|other| name.eq_ignore_ascii_case(other))
        });
        let library = above.parent().filter(|_| is_named);
        let part = directory.strip_prefix(above).ok();
        places.extend(library.zip(part));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_belongs_to_the_source_of_its_library() {
        for (header, source) in [
            ("shared/log.h", "shared/log.c"),
            ("shared/include/log.h", "shared/log.c"),
            ("shared/log.h", "shared/src/log.c"),
            ("config.h", "src/config.c"),
            ("include/log.h", "src/log.c"),
            ("include/log.h", "src/core/log.c"),
            ("include/app/log.h", "src/log.c"),
            ("include/shared/log.h", "src/shared/log.c"),
            ("include/app/net/log.h", "src/net/log.c"),
            ("Core/Inc/log.h", "Core/Src/log.c"),
            ("Include/log.h", "Source/log.c"),
            ("Public/Foo.h", "Private/Foo.cpp"),
            ("headers/log.h", "sources/log.c"),
        ] {
            assert!(implements(Path::new(source), Path::new(header)), "{header}");
        }
        for (header, source) in [
            ("include/net/util.h", "src/db/util.c"),
            ("lib/config.h", "app/config.c"),
            ("a/include/log.h", "b/src/log.c"),
            ("shared/log.h", "shared/log2.c"),
            ("config.h", "src/tools/config.c"),
            ("shared/log.h", "shared/lib/vendor/log.c"),
        ] {
            assert!(
                !implements(Path::new(source), Path::new(header)),
                "{header}"
            );
        }
    }

    #[test]
    fn python_looks_for_a_module_in_a_root() {
        for (file, import, depth) in [
            ("libs/shared/text.py", "shared.text", 1),
            ("libs/shared/text.py", "shared", 1),
            ("libs/shared/__init__.py", "shared", 1),
            ("shared/text.py", "shared.text", 0),
            ("app/app/x.py", "app.x", 1),
            ("app/x.py", "..app.x", 0),
            ("app/x.py", ".", 0),
        ] {
            assert_eq!(
                depth_of_root(Path::new(file), import),
                depth,
                "{file} {import}"
            );
        }
    }
}
