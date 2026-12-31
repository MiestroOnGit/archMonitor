//! Name tokens emitted by scip-java for imports, parents, and constructor types.

mod common;

use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, Site, SourceFile, SourceLinks,
};
use common::{extract, source};
use lang_java::JavaFrontend;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    JavaFrontend.extract_with_links(&cx, files, links).unwrap()
}

const PORT: &str = "package api; public interface Port<T> { void run(); }";

#[test]
fn imports_and_generic_parents_choose_a_copy_by_exact_token() {
    let files = [
        source("one/api/Port.java", PORT),
        source("two/api/Port.java", PORT),
        source("app/App.java", "package app; /* 🪙 */ import api.Port;\nimport api.*;\nimport vendor.Unknown;\nclass App implements Port<String> { public void run() {} }"),
    ];
    let app = &files[2];
    let port = at(&files[1], "Port", 0);
    let mut links = Links::default();
    let plain = extract(files.to_vec());
    assert_eq!(plain, indexed(&files, &links));
    assert_eq!(plain.implementations.len(), 2);
    assert_eq!(plain.edges[0].to_file, None);
    for occurrence in 0..2 {
        links
            .definitions
            .insert(at(app, "Port", occurrence), port.clone());
    }
    links
        .definitions
        .insert(at(app, "Unknown", 0), port.clone());
    let facts = indexed(&files, &links);
    assert_eq!(facts.edges.len(), 2);
    assert_eq!(
        facts.edges[0].to_file.as_deref(),
        Some(Path::new("two/api/Port.java"))
    );
    assert_eq!(facts.edges[0].line, 1);
    assert_eq!(facts.edges[1].to_file, None);
    assert_eq!(facts.unresolved, plain.unresolved);
    assert_eq!(facts.implementations.len(), 1);
    assert_eq!(facts.implementations[0].contract, facts.types[2].id);

    // A relationship on App is independently enough. An override is not.
    links.definitions.remove(&at(app, "Port", 1));
    let targets = vec![
        at(&files[0], "run", 0),
        at(app, "App", 0),
        port.clone(),
        port,
    ];
    links.parents.insert(at(app, "App", 0), targets);
    assert_eq!(indexed(&files, &links), facts);
}

#[test]
fn an_exact_source_parent_wins_over_a_conflicting_index() {
    let files = [
        source("one/api/Port.java", PORT),
        source("two/api/Port.java", PORT),
        source(
            "two/api/App.java",
            "package api; class App implements Port<String> {}",
        ),
    ];
    let mut links = Links::default();
    let other = at(&files[0], "Port", 0);
    links
        .definitions
        .insert(at(&files[2], "Port", 0), other.clone());
    links.parents.insert(at(&files[2], "App", 0), vec![other]);
    assert_eq!(indexed(&files, &links), extract(files.to_vec()));
}

#[test]
fn injected_types_keep_their_own_spans_through_collection() {
    let files = [
        source(
            "values/Order.java",
            "package values; public record Order(String id) {}",
        ),
        source("svc/Order.java", "package svc; public class Order {}"),
        source(
            "app/App.java",
            r#"package app;
import values.Order;
@RequiredArgsConstructor
class App {
    private final Order one, two;
    @Inject Order a, b;
    @Inject void connect(svc.Order service, Order data) {}
    App(String ignored, List<Order> items, svc.Order a, svc.Order b) {}
}"#,
        ),
    ];
    let app = &files[2];
    let mut links = Links::default();
    let plain = extract(files.to_vec());
    assert_eq!(plain, indexed(&files, &links));
    for occurrence in [1, 2, 4, 5] {
        links
            .definitions
            .insert(at(app, "Order", occurrence), at(&files[0], "Order", 0));
    }
    let facts = indexed(&files, &links);
    let labels: Vec<_> = facts
        .injections
        .iter()
        .map(|item| item.collaborators.join(","))
        .collect();
    assert_eq!(labels, ["", "svc.Order", "svc.Order,svc.Order"]);
    assert_eq!(facts.injections[2].collaborator_count, 2);
}

#[test]
fn the_type_behind_an_inherited_nested_interface() {
    let files = [
        source(
            "api/Holder.java",
            "package api; public class Holder { public interface Port<T> {} }",
        ),
        source(
            "api/Base.java",
            "package api; public class Base extends Holder {}",
        ),
        source(
            "app/App.java",
            "package app; import api.Base; public class App implements Base.Port<String> {}",
        ),
    ];
    let mut links = Links::default();
    let plain = extract(files.to_vec());
    assert_eq!(plain.implementations.len(), 1);
    links
        .definitions
        .insert(at(&files[2], "Port", 0), at(&files[0], "Port", 0));
    let facts = indexed(&files, &links);
    let port = facts.types.iter().find(|ty| ty.name == "Port").unwrap();
    assert_eq!(facts.implementations.len(), 2);
    assert_eq!(facts.implementations[1].contract, port.id);
}
