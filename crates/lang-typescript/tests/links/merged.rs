use super::*;

fn occurrences(file: &SourceFile, name: &str) -> Vec<Site> {
    file.contents
        .match_indices(name)
        .map(|(offset, _)| Site::new(&file.relative_path, offset..offset + name.len()))
        .collect()
}

#[test]
fn an_import_cannot_bind_to_an_unrelated_nested_or_named_export() {
    for (api,import,local,target) in [
        (
            "export interface Fee { charge(): void }",
            "import { Fee } from './config.js'",
            "export namespace Other { export interface Fee { oops(): void } }",
            "Fee",
        ),
        (
            "export interface Fee { oops(): void }\nexport default interface Contract { charge(): void }",
            "import Fee from './config.js'",
            "",
            "Contract",
        ),
    ]{
        let api=source("src/config.ts",api);
        let app=source("src/index.ts",&format!("{import};\n{local}\nclass Service implements Fee {{ charge() {{}} }}"));
        let mut links=Links::default();
        links.definitions.insert(token(&app,"Fee"), token(&api,target));
        let facts=indexed(&project(vec![api,app]),&links);
        assert_eq!(facts.implementations.len(),1);
        let id=&facts.implementations[0].contract;
        let ty=facts.types.iter().find(|t|&t.id==id).unwrap();
        assert_eq!(ty.file,Path::new("src/config.ts"));
        assert_eq!(ty.name,target);
    }
}

#[test]
fn every_part_of_a_merged_type_is_checked_through_a_barrel() {
    for (addition, count, implementors) in [
        ("id: string", 0, 0),
        ("charge(): void", 3, 1),
        ("log: () => void", 3, 0),
    ] {
        let api=source("generated/config.ts",&format!("export interface Contract {{ amount:number }}\nexport interface Contract {{ {addition} }}"));
        let app = source(
            "src/index.ts",
            r#"import { Fee } from "./barrel.js"
type Alias = Fee
class Service implements Alias {
  constructor(a: Fee, b: Fee, c: Array<Fee>) {}
  charge() {}
}"#,
        );
        let barrel = source(
            "src/barrel.ts",
            "export { Contract as Fee } from '../generated/config.js'",
        );
        let mut links = Links::default();
        let mut parts = occurrences(&api, "Contract");
        parts.reverse();
        for site in occurrences(&app, "Fee") {
            links.parts.insert(site, parts.clone());
        }
        links
            .definitions
            .insert(token(&app, "Alias"), occurrences(&app, "Alias")[0].clone());
        let facts = indexed(&project(vec![api, app, barrel]), &links);
        assert_eq!(facts.injections[0].collaborator_count, count, "{addition}");
        assert_eq!(facts.implementations.len(), implementors, "{addition}");
    }
}

#[test]
fn two_distinct_declarations_are_not_a_merged_type() {
    let a = source("a.ts", "export interface Port { run(): void }");
    let b = source("b.ts", "export interface Port { run(): void }");
    let app = source("app.ts", "class C implements Alias { run() {} }");
    let mut links = Links::default();
    links.parts.insert(
        token(&app, "Alias"),
        vec![token(&a, "Port"), token(&b, "Port")],
    );
    assert!(indexed(&project(vec![a, b, app]), &links)
        .implementations
        .is_empty());
}

#[test]
fn a_private_namesake_does_not_hide_a_reexport() {
    let api = source(
        "generated/config.ts",
        "export interface Contract { charge(): void }",
    );
    let barrel = source("src/barrel.ts", "interface Fee { unused(): void }\nexport { Contract as Fee } from '../generated/config.js'");
    let app = source(
        "src/index.ts",
        "import { Fee } from './barrel.js';\nclass Service implements Fee { charge() {} }",
    );
    let mut links = Links::default();
    links
        .definitions
        .insert(token(&app, "Fee"), token(&api, "Contract"));
    let facts = indexed(&project(vec![api, barrel, app]), &links);
    assert_eq!(facts.implementations.len(), 1);
    let target = &facts.implementations[0].contract;
    assert_eq!(
        facts.types.iter().find(|ty| &ty.id == target).unwrap().name,
        "Contract"
    );
}
