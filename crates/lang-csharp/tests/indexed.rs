//! Type occurrences and implementation relationships emitted by scip-dotnet.

mod common;

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, Site, SourceFile, SourceLinks,
};
use common::{extract, source};
use lang_csharp::CSharpFrontend;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
struct Links {
    definitions: HashMap<Site, Site>,
    declarations: HashMap<Site, Vec<Site>>,
    parents: HashMap<Site, Vec<Site>>,
}

impl SourceLinks for Links {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.definitions.get(site).cloned()
    }

    fn declarations(&self, site: &Site) -> Vec<Site> {
        self.declarations
            .get(site)
            .cloned()
            .unwrap_or_else(|| self.definition(site).into_iter().collect())
    }
    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        None
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.parents.get(site).cloned().unwrap_or_default()
    }
}

fn at(file: &SourceFile, name: &str, occurrence: usize) -> Site {
    let (start, _) = file.contents.match_indices(name).nth(occurrence).unwrap();
    Site::new(&file.relative_path, start..start + name.len())
}

fn indexed(files: &[SourceFile], links: &Links) -> LanguageFacts {
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["src".into()],
        files: files.to_vec(),
        with_tests: false,
    };
    CSharpFrontend
        .extract_with_links(&cx, files, links)
        .unwrap()
}

#[test]
fn namespace_alias_and_wrapped_record_use_exact_type_spans() {
    let files = [
        source("src/Model.cs", "namespace Model;\npublic interface Port { void Run(); }\npublic record Options(int N);\npublic class Clock {}"),
        source("src/Pay.cs", r#"using API = Model;
using Plan = Model.Options;
using System.Collections.Generic;
namespace App;
// Größen 🪙
public class Pay : API.Port {
    public Pay(List<Plan> items, API.Clock a, API.Clock b) {}
    public void Run() {}
}"#),
    ];
    let model = &files[0];
    let app = &files[1];
    let mut links = Links::default();
    let plain = extract(files.to_vec());
    assert_eq!(plain, indexed(&files, &links));
    assert!(plain.implementations.is_empty());
    assert_eq!(plain.injections[0].collaborator_count, 3);
    let port = at(model, "Port", 0);
    links.definitions.insert(at(app, "Port", 0), port.clone());
    links
        .definitions
        .insert(at(app, "Plan", 1), at(model, "Options", 0));
    let facts = indexed(&files, &links);
    assert_eq!(facts.edges, plain.edges);
    assert_eq!(facts.implementations.len(), 1);
    let target = facts.types.iter().find(|ty| ty.name == "Port").unwrap();
    assert_eq!(facts.implementations[0].contract, target.id);
    assert_eq!(
        facts.injections[0].collaborators,
        ["API.Clock", "API.Clock"]
    );
    assert_eq!(facts.injections[0].collaborator_count, 2);

    links.definitions.remove(&at(app, "Port", 0));
    let targets = vec![at(model, "Run", 0), at(app, "Pay", 0), port.clone(), port];
    links.parents.insert(at(app, "Pay", 0), targets);
    assert_eq!(indexed(&files, &links), facts);
}

#[test]
fn partial_types_and_generic_arguments_resolve_to_the_canonical_declaration() {
    let files = [
        source(
            "src/First.cs",
            "namespace Model; public partial interface Port<T> {}",
        ),
        source(
            "src/Second.cs",
            "namespace Model; public partial interface Port<T> {}",
        ),
        source(
            "src/App.cs",
            "using API = Model; namespace App; class Pay : API.Port<string> {}",
        ),
    ];
    let mut links = Links::default();
    links
        .definitions
        .insert(at(&files[2], "Port", 0), at(&files[1], "Port", 0));
    let facts = indexed(&files, &links);
    let target = facts.types.iter().find(|ty| ty.name == "Port").unwrap();
    assert_eq!(target.file, files[0].relative_path);
    assert_eq!(facts.implementations[0].contract, target.id);
}

#[test]
fn a_source_binding_wins_and_each_injected_member_uses_its_own_span() {
    let files = [
        source(
            "src/Model.cs",
            "namespace Model; public record Options(int N); public interface Port {}",
        ),
        source(
            "src/App.cs",
            r#"using Plan = Model.Options;
namespace App;
public class Pay(Plan plan, Clock clock) : Model.Port {
    [Inject] Plan a, b;
    [Inject] Plan Data { get; set; }
    [Inject] void Setup(Plan p, Clock service) {}
}"#,
        ),
    ];
    let mut links = Links::default();
    let data = at(&files[0], "Options", 0);
    links
        .definitions
        .insert(at(&files[1], "Port", 0), data.clone());
    for occurrence in 1..=4 {
        links
            .definitions
            .insert(at(&files[1], "Plan", occurrence), data.clone());
    }
    let facts = indexed(&files, &links);
    assert_eq!(
        facts.implementations,
        extract(files.to_vec()).implementations
    );
    assert_eq!(facts.injections.len(), 2);
    assert!(facts
        .injections
        .iter()
        .all(|item| item.collaborators == ["Clock"]));
}

#[test]
fn a_partial_type_has_one_dependency_and_no_arbitrary_file() {
    let files = [
        source(
            "First.cs",
            "namespace Model; public partial interface Port {}",
        ),
        source(
            "Second.cs",
            "namespace Model; public partial interface Port {}",
        ),
        source(
            "App.cs",
            "namespace Shop { using P = Model.Port; class Impl : P {} }",
        ),
    ];
    let site = at(&files[2], "Port", 0);
    let mut links = Links::default();
    links.declarations.insert(
        site.clone(),
        vec![at(&files[0], "Port", 0), at(&files[1], "Port", 0)],
    );
    let facts = indexed(&files, &links);
    assert_eq!(facts.edges.len(), 1);
    assert_eq!(facts.edges[0].to_package.as_str(), "csharp:Model");
    assert_eq!(facts.edges[0].to_file, None);
    assert_eq!(facts.implementations.len(), 1);
    links
        .declarations
        .get_mut(&site)
        .unwrap()
        .push(at(&files[2], "Impl", 0));
    assert_eq!(indexed(&files, &links), extract(files.to_vec()));
}

#[test]
fn static_and_global_usings_identify_the_imported_arity() {
    let files = [
        source(
            "A.cs",
            "namespace Model; public interface Port {} public static class Tools {}",
        ),
        source(
            "B.cs",
            "namespace Model; public interface Port<T> {} public static class Tools<T> {}",
        ),
        source("Global.cs", "global using P = Model.Port<int>;"),
        source(
            "App.cs",
            "using static Model.Tools<int>; namespace App; class Service : P {}",
        ),
    ];
    let mut links = Links::default();
    let source = extract(files.to_vec());
    assert_eq!(source, indexed(&files, &links));
    for (file, name) in [(2, "Port"), (3, "Tools")] {
        links
            .definitions
            .insert(at(&files[file], name, 0), at(&files[1], name, 0));
    }
    let facts = indexed(&files, &links);
    assert_eq!(facts.edges.len(), 2);
    assert!(facts
        .edges
        .iter()
        .all(|edge| edge.to_file.as_ref() == Some(&files[1].relative_path)));
    assert!(facts.implementations[0]
        .contract
        .as_str()
        .contains("Port`1"));
    links
        .definitions
        .insert(at(&files[2], "Port", 0), at(&files[0], "Port", 0));
    assert_eq!(
        indexed(&files, &links).implementations,
        source.implementations
    );
}

#[test]
fn indexed_project_service_named_datetime_is_counted_in_each_position() {
    let files=[
        source("Model.cs","namespace Model; public class DateTime {}"),
        source("App.cs","namespace App; class Service(Model.DateTime time, System.DateTime other) { [Inject] List<Model.DateTime> dates; }"),
    ];
    let mut links = Links::default();
    for at_use in [0, 2] {
        links.definitions.insert(
            at(&files[1], "DateTime", at_use),
            at(&files[0], "DateTime", 0),
        );
    }
    let facts = indexed(&files, &links);
    assert_eq!(facts.injections.len(), 2);
    assert_eq!(facts.injections[0].collaborators, ["Model.DateTime"]);
    assert_eq!(facts.injections[1].collaborators, ["List<Model.DateTime>"]);
}

#[test]
fn declarations_colliding_by_arity_are_filtered_before_merging() {
    let files = [
        source("A.cs", "namespace Model; public static class Tools {} public interface Port {}"),
        source("B.cs", "namespace Model; public static class Tools<T> {} public interface Port<T> {}"),
        source("App.cs", "using API = Model; using static Model.Tools<int>; namespace App; class Shop : API.Port<string> {}"),
    ];
    let mut links = Links::default();
    for name in ["Tools", "Port"] {
        links.declarations.insert(
            at(&files[2], name, 0),
            vec![at(&files[0], name, 0), at(&files[1], name, 0)],
        );
    }
    let facts = indexed(&files, &links);
    assert_eq!(
        facts.edges[1].to_file.as_ref(),
        Some(&files[1].relative_path)
    );
    assert!(facts.implementations[0]
        .contract
        .as_str()
        .contains("Port`1"));
    links
        .declarations
        .get_mut(&at(&files[2], "Port", 0))
        .unwrap()
        .push(at(&files[2], "Shop", 0));
    assert!(indexed(&files, &links).implementations.is_empty());
}

#[test]
fn partial_records_and_partial_services_have_one_identity_per_injection() {
    let files = [
        source("A.cs","namespace Model; public partial record Price(int N); public partial class Clock {}"),
        source("B.cs","namespace Model; public partial record Price {} public partial class Clock {}"),
        source("App.cs","using Fee = Model.Price; using Time = Model.Clock; namespace App; class Shop(List<Fee> fees, Fee fee, Time clock) {}"),
    ];
    let mut links = Links::default();
    for (name, target, use_at) in [
        ("Fee", "Price", 1),
        ("Fee", "Price", 2),
        ("Time", "Clock", 1),
    ] {
        links.declarations.insert(
            at(&files[2], name, use_at),
            vec![at(&files[0], target, 0), at(&files[1], target, 0)],
        );
    }
    assert_eq!(
        indexed(&files, &links).injections[0].collaborators,
        ["Time"]
    );
    links
        .declarations
        .get_mut(&at(&files[2], "Fee", 2))
        .unwrap()
        .push(at(&files[1], "Clock", 0));
    assert_eq!(
        indexed(&files, &links).injections[0].collaborators,
        ["Fee", "Time"]
    );
}

#[test]
fn a_verified_base_disambiguates_usings_without_overriding_a_qualified_parent() {
    let files = [
        source("A.cs", "namespace A; public interface Port {}"),
        source("B.cs", "namespace B; public interface Port {}"),
        source(
            "App.cs",
            "using A; using B; namespace App; class Shop : Port {} class Order : A.Port {}",
        ),
    ];
    let mut links = Links::default();
    for pos in [0, 1] {
        links
            .definitions
            .insert(at(&files[2], "Port", pos), at(&files[1], "Port", 0));
    }
    let facts = indexed(&files, &links);
    assert!(facts.implementations[0]
        .contract
        .as_str()
        .contains("A.Port"));
    assert!(facts.implementations[1]
        .contract
        .as_str()
        .contains("B.Port"));
}
