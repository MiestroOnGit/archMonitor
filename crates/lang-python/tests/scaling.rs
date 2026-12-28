//! Imports and base classes of a project with many modules.
//!
//! The cost of an import must not grow with the number of files. Time depends
//! on the machine, so the work is counted in allocations instead: a search
//! through all files for one import made several for each file that it read.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile, UnresolvedDependency,
};
use lang_python::PythonFrontend;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MODULES: usize = 10;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

/// The system allocator, which also counts what the calling thread asks for.
struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_allocation() {
    // A thread that is shutting down has no counter left.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

// SAFETY: every request goes to the system allocator unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn source(path: String, contents: String) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(&path),
        relative_path: PathBuf::from(path),
        language: LanguageId::python(),
        contents,
    }
}

fn module_path(package: usize, module: usize) -> String {
    format!("src/pkg{package}/mod{module}.py")
}

/// `packages` packages of ten modules. A module imports the next module of its
/// package and the one before it from two other packages, in every form that
/// an import has. Each package has classes of the same names.
fn project(packages: usize) -> Vec<SourceFile> {
    let mut files = Vec::new();
    for package in 0..packages {
        files.push(source(
            format!("src/pkg{package}/__init__.py"),
            String::new(),
        ));
        for module in 0..MODULES {
            let contents = module_text(packages, package, module);
            files.push(source(module_path(package, module), contents));
        }
    }
    files
}

fn module_text(packages: usize, package: usize, module: usize) -> String {
    let (near, far) = ((package + 1) % packages, (package + 2) % packages);
    let (before, next) = ((module + MODULES - 1) % MODULES, (module + 1) % MODULES);
    format!(
        "import os\n\
         from pkg{near}.mod{before} import Thing{before}\n\
         import pkg{far}.mod{before}\n\
         from . import mod{next}\n\
         from .mod{next} import Port{next}\n\
         \n\
         class Port{module}:\n    pass\n\
         \n\
         class Thing{module}(Port{next}):\n    pass\n"
    )
}

/// The file that each import line of a module must lead to.
fn expected_targets(packages: usize, package: usize, module: usize) -> [(u32, String); 4] {
    let (near, far) = ((package + 1) % packages, (package + 2) % packages);
    let (before, next) = ((module + MODULES - 1) % MODULES, (module + 1) % MODULES);
    [
        (2, module_path(near, before)),
        (3, module_path(far, before)),
        (4, module_path(package, next)),
        (5, module_path(package, next)),
    ]
}

fn context(files: &[SourceFile]) -> ExtractContext {
    ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("/project/src")],
        files: files.to_vec(),
        with_tests: false,
    }
}

fn extract(files: &[SourceFile]) -> LanguageFacts {
    PythonFrontend
        .extract(&context(files), files)
        .expect("extract")
}

/// What it costs this thread to extract a project of `packages` packages.
fn allocations_to_extract(packages: usize) -> u64 {
    let files = project(packages);
    let cx = context(&files);
    let before = ALLOCATIONS.with(Cell::get);
    let facts = PythonFrontend.extract(&cx, &files).expect("extract");
    let after = ALLOCATIONS.with(Cell::get);
    assert_eq!(facts.edges.len(), 4 * packages * MODULES);
    after - before
}

#[test]
fn every_import_of_a_large_project_finds_its_module() {
    let packages = 30;
    let facts = extract(&project(packages));
    let targets: HashMap<(&Path, u32), &Path> = facts
        .edges
        .iter()
        .map(|edge| {
            let to_file = edge.to_file.as_deref().expect("a project file");
            ((edge.from_file.as_path(), edge.line), to_file)
        })
        .collect();
    assert_eq!(targets.len(), facts.edges.len(), "one edge for each import");
    assert_eq!(facts.edges.len(), 4 * packages * MODULES);
    for package in 0..packages {
        for module in 0..MODULES {
            let from = module_path(package, module);
            for (line, to) in expected_targets(packages, package, module) {
                let found = targets.get(&(Path::new(&from), line));
                assert_eq!(found, Some(&Path::new(&to)), "{from}:{line}");
            }
        }
    }
    assert_eq!(facts.unresolved.len(), packages * MODULES);
    let is_library = |import: &UnresolvedDependency| import.target == "os" && import.external;
    assert!(facts.unresolved.iter().all(is_library));
}

#[test]
fn a_base_class_is_the_imported_one_among_many_of_its_name() {
    let packages = 30;
    let facts = extract(&project(packages));
    let types = facts.types.iter();
    let file_of: HashMap<_, _> = types.map(|ty| (&ty.id, ty.file.as_path())).collect();
    let bases = facts.implementations.iter();
    let base_of: HashMap<&Path, &Path> = bases
        .map(|item| (item.file.as_path(), file_of[&item.contract]))
        .collect();
    assert_eq!(facts.implementations.len(), packages * MODULES);
    for package in 0..packages {
        for module in 0..MODULES {
            // `pkg3/mod9.py` has `class Thing9(Port0)`, and it imports the
            // `Port0` of `pkg3/mod0.py`. Every package has a `Port0`.
            let from = module_path(package, module);
            let base = module_path(package, (module + 1) % MODULES);
            let found = base_of.get(Path::new(&from));
            assert_eq!(found, Some(&Path::new(&base)), "{from}");
        }
    }
}

#[test]
fn the_cost_of_an_import_does_not_grow_with_the_project() {
    let small = allocations_to_extract(10);
    let large = allocations_to_extract(40);
    // Four times the files need four times the work, and some room. A search
    // through all files for each import needed about fifteen times as much.
    assert!(
        large <= small * 6,
        "110 files took {small} allocations, 440 files took {large}"
    );
}
