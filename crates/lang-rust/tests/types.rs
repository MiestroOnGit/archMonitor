#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::TypeKind;
use extract::extract_root;
use project::{write_crate, TempProject};

#[test]
fn extracts_traits_as_contracts_and_impls_as_implementations() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub trait Greeter {
    fn greet(&self) -> String;
}

pub struct English;

impl English {
    pub fn new() -> Self { Self }
}

impl Greeter for English {
    fn greet(&self) -> String { "hi".into() }
}

pub struct French;
impl Greeter for French {
    fn greet(&self) -> String { "salut".into() }
}
"#,
        )],
    );

    let facts = extract_root(&project.root);
    let greeter = facts
        .types
        .iter()
        .find(|ty| ty.name == "Greeter")
        .expect("Greeter trait");
    assert_eq!(greeter.kind, TypeKind::Trait);
    assert!(greeter.is_contract);
    assert!(!greeter.is_concrete);

    let english = facts
        .types
        .iter()
        .find(|ty| ty.name == "English")
        .expect("English struct");
    assert_eq!(english.kind, TypeKind::Struct);
    assert!(english.is_concrete);

    assert_eq!(facts.implementations.len(), 2);
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.contract == greeter.id && item.implementor == english.id }));
}

#[test]
fn nested_types_inside_functions_and_impls_are_nested() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Outer;

impl Outer {
    pub fn build() {
        struct LocalHelper;
        enum LocalState { Ready }
    }
}

pub fn free() {
    struct FunctionLocal;
}

mod inner {
    pub struct Packaged;
}
"#,
        )],
    );

    let facts = extract_root(&project.root);
    assert_nested_function_types(&facts);
    assert_packaged_module_type(&facts);
}

fn assert_nested_function_types(facts: &archmonitor_plugin_api::LanguageFacts) {
    let local = type_named(facts, "LocalHelper");
    assert!(local.is_nested);
    assert!(local.nested_in_function);

    let state = type_named(facts, "LocalState");
    assert!(state.is_nested);
    assert_eq!(state.kind, TypeKind::Enum);

    let function_local = type_named(facts, "FunctionLocal");
    assert!(function_local.is_nested);
    assert!(function_local.nested_in_function);
}

fn assert_packaged_module_type(facts: &archmonitor_plugin_api::LanguageFacts) {
    let packaged = type_named(facts, "Packaged");
    assert!(!packaged.is_nested);
    assert!(
        facts.packages.iter().any(|pkg| pkg.name == "demo::inner"),
        "nested modules are packages"
    );
}

fn type_named<'a>(
    facts: &'a archmonitor_plugin_api::LanguageFacts,
    name: &str,
) -> &'a archmonitor_plugin_api::TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.name == name)
        .unwrap_or_else(|| panic!("missing type {name}"))
}
