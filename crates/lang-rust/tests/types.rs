#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::{LanguageFrontend, Site, SourceLinks, TypeKind};
use extract::{extract_root, load_project};
use lang_rust::RustFrontend;
use project::{write_crate, TempProject};
use std::path::{Path, PathBuf};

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

struct Definitions(Vec<(Site, Site)>);

impl SourceLinks for Definitions {
    fn definition(&self, site: &Site) -> Option<Site> {
        let (_, target) = self.0.iter().find(|(source, _)| site == source)?;
        Some(target.clone())
    }

    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        panic!("a Rust type reference cannot establish the imported module")
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        panic!("Rust uses the explicit impl block")
    }
}

#[test]
fn reexported_trait_type_and_constructor_argument_resolve_by_their_tokens() {
    let api = "pub trait Port { fn charge(&self); }\npub enum Options { Small, Large }\npub struct Pay;\n";
    let relay = "pub use crate::api::{Port as Payable, Options as Params, Pay as Client};\n";
    let lib = "pub mod api;
pub mod relay;
use relay::{Payable, Params, Client};
pub struct Log;
impl Payable for Client { fn charge(&self) {} }
impl Client { pub fn new(_p: Option<Params>, _l: Log) -> Self { Client } }
";
    let project = TempProject::new();
    write_crate(
        &project.root,
        "probe",
        &[
            ("src/api.rs", api),
            ("src/relay.rs", relay),
            ("src/lib.rs", lib),
        ],
    );
    let (cx, files) = load_project(&project.root);
    let plain = RustFrontend.extract(&cx, &files).unwrap();
    assert!(plain.implementations.is_empty());
    assert!(plain.injections.is_empty());
    // Zero-based UTF-8 ranges emitted by rust-analyzer 0.3.3170.
    let reference = |row: usize, left, right| {
        let offset: usize = lib.split_inclusive('\n').take(row).map(str::len).sum();
        Site::new(Path::new("src/lib.rs"), offset + left..offset + right)
    };
    let declaration = |name: &str| {
        let start = api.find(name).unwrap();
        Site::new(Path::new("src/api.rs"), start..start + name.len())
    };
    let mut links = Definitions(vec![
        (reference(4, 5, 12), declaration("Port")),
        (reference(4, 17, 23), declaration("Pay")),
        (reference(5, 5, 11), declaration("Pay")),
    ]);
    let extract =
        |links: &Definitions| RustFrontend.extract_with_links(&cx, &files, links).unwrap();
    let before = extract(&links);
    assert_eq!(
        before.injections[0].collaborators,
        ["Option<Params>", "Log"]
    );
    links.0.push((reference(5, 36, 42), declaration("Options")));
    let facts = extract(&links);
    assert_eq!(facts.edges, plain.edges);
    assert_eq!(facts.unresolved, plain.unresolved);
    assert_eq!(facts.implementations.len(), 1);
    let pay = &type_named(&facts, "Pay").id;
    assert_eq!(&facts.implementations[0].implementor, pay);
    assert_eq!(
        facts.implementations[0].contract,
        type_named(&facts, "Port").id
    );
    assert_eq!(&facts.injections[0].type_id, pay);
    assert_eq!(facts.injections[0].collaborators, ["Log"]);
    assert_eq!(facts.injections[0].collaborator_count, 1);
    for invalid in ["charge", "Options"] {
        links.0[0].1 = declaration(invalid);
        assert!(extract(&links).implementations.is_empty());
    }
}

#[test]
fn explicit_and_blanket_impls_keep_their_source_meaning_on_conflict() {
    let code = "pub trait Port {}
pub trait Other {}
pub trait Open {}
pub struct Pay;
impl Port for Pay {}
impl<T> Open for T {}
impl<T: Port> Port for Box<T> {}
";
    let project = TempProject::new();
    write_crate(&project.root, "probe", &[("src/lib.rs", code)]);
    let (cx, files) = load_project(&project.root);
    let plain = RustFrontend.extract(&cx, &files).unwrap();
    let token = |name: &str| {
        let start = code.find(name).unwrap();
        Site::new(Path::new("src/lib.rs"), start..start + name.len())
    };
    let start = code.find("Port for Pay").unwrap();
    let conflict = Site::new(Path::new("src/lib.rs"), start..start + 4);
    let links = Definitions(vec![(conflict, token("Other"))]);
    let facts = RustFrontend
        .extract_with_links(&cx, &files, &links)
        .unwrap();
    assert_eq!(facts, plain);
    assert!(!type_named(&facts, "Open").is_contract);
    assert_eq!(facts.implementations.len(), 1);
}

#[test]
fn a_definition_resolves_a_name_shared_by_several_traits() {
    let code = "mod a { pub trait Port {} }
mod b { pub trait Port {} }
use b::*;
struct Pay;
impl Port for Pay {}
";
    let project = TempProject::new();
    write_crate(&project.root, "probe", &[("src/lib.rs", code)]);
    let (cx, files) = load_project(&project.root);
    let token = |start: usize| Site::new(Path::new("src/lib.rs"), start..start + 4);
    let ports: Vec<_> = code
        .match_indices("Port")
        .map(|(offset, _)| token(offset))
        .collect();
    let extract =
        |links: &Definitions| RustFrontend.extract_with_links(&cx, &files, links).unwrap();
    let plain = RustFrontend.extract(&cx, &files).unwrap();
    assert_eq!(extract(&Definitions(vec![])), plain);
    let links = Definitions(vec![(ports[2].clone(), ports[1].clone())]);
    let facts = extract(&links);
    let target = &facts.implementations[0].contract;
    let found = facts.types.iter().find(|ty| &ty.id == target).unwrap();
    assert_eq!(found.qualified_name, "probe::b::Port");
    assert_ne!(*target, plain.implementations[0].contract);
}

#[test]
fn module_segments_keep_the_import_route_and_type_aliases_require_both_links() {
    let lib = "pub mod model;
pub mod facade { pub use crate::model::inner::Order; }
pub mod orders {
    use crate::model as m;
    pub use m::inner::{Order as Item, Billing};
    use crate::facade::Order;
    pub type Alias = Item;
    pub type Bill = Billing;
    pub trait Pay {}
    impl Pay for Bill {}
    pub struct Service;
    impl Service {
        pub fn new<'a>(_: &'a Alias, _: &Order, _: crate::model::String) -> Self { Service }
    }
}
";
    let model = "pub struct String;
pub mod inner {
    pub enum Order { New }
    pub struct Billing;
}
";
    let project = TempProject::new();
    write_crate(
        &project.root,
        "probe",
        &[("src/lib.rs", lib), ("src/model.rs", model)],
    );
    let (cx, files) = load_project(&project.root);
    let plain = RustFrontend.extract(&cx, &files).unwrap();
    // Zero-based UTF-8 ranges emitted by rust-analyzer 0.3.3097.
    let reference = |row: usize, left, right| {
        let offset: usize = lib.split_inclusive('\n').take(row).map(str::len).sum();
        Site::new(Path::new("src/lib.rs"), offset + left..offset + right)
    };
    let declaration = |name: &str| {
        let start = model.find(name).unwrap();
        Site::new(Path::new("src/model.rs"), start..start + name.len())
    };
    let extract =
        |links: &Definitions| RustFrontend.extract_with_links(&cx, &files, links).unwrap();
    let mut links = Definitions(vec![
        (reference(4, 23, 28), declaration("Order")),
        (reference(5, 23, 28), declaration("Order")),
        (reference(9, 17, 21), reference(7, 13, 17)),
        (reference(12, 30, 35), reference(6, 13, 18)),
    ]);
    assert_eq!(extract(&links), plain);
    links.0.extend([
        (reference(4, 15, 20), declaration("inner")),
        (reference(6, 21, 25), declaration("Order")),
        (reference(7, 20, 27), declaration("Billing")),
        (reference(12, 41, 46), declaration("Order")),
        (reference(12, 65, 71), declaration("String")),
    ]);
    let linked = extract(&links);
    let route = |path: &str| {
        linked
            .edges
            .iter()
            .find(|e| e.raw_target == path)
            .unwrap()
            .to_package
            .as_str()
    };
    assert_eq!(route("m::inner::Order"), "rust:probe::model::inner");
    assert_eq!(route("crate::facade::Order"), "rust:probe::facade");
    assert!(linked.unresolved.is_empty());
    assert_eq!(
        linked.implementations[0].implementor,
        type_named(&linked, "Billing").id
    );
    assert_eq!(linked.injections[0].collaborators, ["crate::model::String"]);
    links.0[4].1 = declaration("Billing");
    assert_eq!(extract(&links).edges, plain.edges);
}

#[path = "types/indexed.rs"]
mod indexed;
