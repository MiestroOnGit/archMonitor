use super::{
    load_project, type_named, write_crate, Definitions, LanguageFrontend, Path, RustFrontend, Site,
    TempProject,
};

fn at(source: &str, name: &str, occurrence: usize) -> Site {
    let start = source.match_indices(name).nth(occurrence).unwrap().0;
    Site::new(Path::new("src/lib.rs"), start..start + name.len())
}

#[test]
fn an_unrelated_single_suffix_cannot_hide_a_verified_local_impl_alias() {
    let code = "mod other { pub struct Alias; }
pub struct Pay;
pub type Alias = Pay;
trait Port {}
impl Port for Alias {}
impl Alias { pub fn new(_: Service) -> Self { Pay } }";
    let project = TempProject::new();
    write_crate(&project.root, "probe", &[("src/lib.rs", code)]);
    let (cx, files) = load_project(&project.root);
    let mut links = Definitions(vec![
        (at(code, "Alias", 2), at(code, "Alias", 1)),
        (at(code, "Alias", 3), at(code, "Alias", 1)),
    ]);
    let extract =
        |links: &Definitions| RustFrontend.extract_with_links(&cx, &files, links).unwrap();
    assert_eq!(extract(&links), RustFrontend.extract(&cx, &files).unwrap());
    links.0.push((at(code, "Pay", 1), at(code, "Pay", 0)));
    let facts = extract(&links);
    let pay = &type_named(&facts, "Pay").id;
    assert_eq!(&facts.implementations[0].implementor, pay);
    assert_eq!(&facts.injections[0].type_id, pay);
}

#[test]
fn chained_module_routes_require_each_direct_module_reference() {
    let code = "mod model { pub mod inner { pub mod nested { pub struct Item; } } }
mod app {
    use crate::model as m;
    use m::inner as n;
    use n::nested::Item;
}";
    let project = TempProject::new();
    write_crate(&project.root, "probe", &[("src/lib.rs", code)]);
    let (cx, files) = load_project(&project.root);
    let mut links = Definitions(vec![
        (at(code, "nested", 1), at(code, "nested", 0)),
        (at(code, "Item", 1), at(code, "Item", 0)),
    ]);
    let extract =
        |links: &Definitions| RustFrontend.extract_with_links(&cx, &files, links).unwrap();
    assert_eq!(extract(&links), RustFrontend.extract(&cx, &files).unwrap());
    links.0.push((at(code, "inner", 1), at(code, "inner", 0)));
    let facts = extract(&links);
    let edge = facts
        .edges
        .iter()
        .find(|e| e.raw_target == "n::nested::Item")
        .unwrap();
    assert_eq!(edge.to_package.as_str(), "rust:probe::model::inner::nested");
}

#[test]
fn only_identity_type_arguments_are_transparent() {
    for (args, transparent) in [("T,U", true), ("U,T", false), ("T,T", false)] {
        let code = format!(
            "struct Item<T,U>(T,U);
type Named<T,U> = Item<{args}>;
trait Port {{}}
impl Port for Named<u8,u16> {{}}"
        );
        let project = TempProject::new();
        write_crate(&project.root, "probe", &[("src/lib.rs", &code)]);
        let (cx, files) = load_project(&project.root);
        let links = Definitions(vec![
            (at(&code, "Named", 1), at(&code, "Named", 0)),
            (at(&code, "Item", 1), at(&code, "Item", 0)),
        ]);
        let facts = RustFrontend
            .extract_with_links(&cx, &files, &links)
            .unwrap();
        let found = facts
            .implementations
            .iter()
            .any(|i| i.implementor == type_named(&facts, "Item").id);
        assert_eq!(found, transparent, "{args}");
    }
}
