//! Methods that a struct gets from an embedded type of a library, which the
//! source does not show.

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, SourceFile,
};
use lang_go::GoFrontend;
use std::path::PathBuf;

/// The implementations in a package `store`, as implementor and contract.
fn implementations(code: &str) -> Vec<(String, String)> {
    let file = SourceFile {
        path: PathBuf::from("/project/store/store.go"),
        relative_path: PathBuf::from("store/store.go"),
        language: LanguageId::go(),
        contents: format!("package store\n\n{code}"),
    };
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: Vec::new(),
        files: vec![file.clone()],
        with_tests: false,
    };
    let facts: LanguageFacts = GoFrontend.extract(&cx, &[file]).unwrap();
    let name = |id| {
        let ty = facts.types.iter().find(|ty| &ty.id == id).unwrap();
        ty.name.clone()
    };
    let found = facts.implementations.iter();
    let mut found: Vec<_> = found
        .map(|item| (name(&item.implementor), name(&item.contract)))
        .collect();
    found.sort();
    found
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    let pair = |(from, to): &(&str, &str)| (from.to_string(), to.to_string());
    expected.iter().map(pair).collect()
}

const SINK: &str = "type Sink interface { Write(p []byte) (int, error) }\n";

#[test]
fn methods_of_an_embedded_library_type_may_implement_an_interface() {
    let found = implementations(
        "import (\n\t\"bytes\"\n\t\"sync\"\n)\n\ntype Locker interface { Lock(); Unlock() }\ntype Guard struct { sync.Mutex }\ntype Sink interface { Write(p []byte) (int, error) }\ntype Buffer struct { *bytes.Buffer }\n",
    );
    assert_eq!(found, pairs(&[("Buffer", "Sink"), ("Guard", "Locker")]));
}

#[test]
fn a_library_type_may_come_through_an_embedded_project_type() {
    let code = "import \"database/sql\"\n\ntype Querier interface { Query(q string) error }\ntype Base struct { *sql.DB }\ntype Repo struct { Base }\ntype Plain struct { name string }\n";
    let found = implementations(code);
    assert_eq!(found, pairs(&[("Base", "Querier"), ("Repo", "Querier")]));
}

/// Only an interface that no type is known to implement gets such a guess.
#[test]
fn a_known_implementation_leaves_no_room_for_a_guess() {
    let code = format!(
        "import \"bytes\"\n\n{SINK}type Buffer struct {{ *bytes.Buffer }}\ntype File struct{{}}\nfunc (File) Write(p []byte) (int, error) {{ return 0, nil }}\n"
    );
    assert_eq!(implementations(&code), pairs(&[("File", "Sink")]));

    // An assertion says what the methods do not show.
    let code = format!("{code}var _ Sink = Buffer{{}}\n");
    let both = pairs(&[("Buffer", "Sink"), ("File", "Sink")]);
    assert_eq!(implementations(&code), both);
}

#[test]
fn a_library_type_gives_no_unexported_method_and_none_that_the_struct_declares() {
    let code = format!(
        "import \"bytes\"\n\n{SINK}type Sealed interface {{ seal() }}\ntype Mixed interface {{ Len() int; seal() }}\ntype Buffer struct {{ *bytes.Buffer }}\nfunc (Buffer) Write(text string) {{}}\n"
    );
    assert_eq!(implementations(&code), []);
}

/// A struct embeds a mutex to lock itself. The methods of the mutex are known,
/// so it does not seem to have every method that an interface asks for.
#[test]
fn a_struct_with_a_mutex_has_the_methods_of_the_mutex_only() {
    let code = format!(
        "import (\n\tsy \"sync\"\n\t\"sync\"\n)\n\n{SINK}type Locker interface {{ Lock(); Unlock() }}\ntype Reader interface {{ RLock(); RUnlock() }}\ntype Cache struct {{ sync.RWMutex }}\ntype Guard struct {{ sy.Mutex }}\ntype Group struct {{ sync.WaitGroup; sync.Once }}\n"
    );
    assert_eq!(
        implementations(&code),
        pairs(&[
            ("Cache", "Locker"),
            ("Cache", "Reader"),
            ("Guard", "Locker")
        ])
    );
}
