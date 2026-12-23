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
