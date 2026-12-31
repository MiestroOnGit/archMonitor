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
    parents: HashMap<Site, Vec<Site>>,
}

impl SourceLinks for Links {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.definitions.get(site).cloned()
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
