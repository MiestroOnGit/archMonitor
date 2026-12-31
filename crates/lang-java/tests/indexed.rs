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
    required: std::sync::Mutex<Vec<Site>>,
}

impl SourceLinks for Links {
    fn finish(&self, request: archmonitor_plugin_api::LinkRequest<'_>, accepted: bool) {
        use archmonitor_plugin_api::{LinkQuestion, LinkUse};
        if request.local && request.consumer == LinkUse::Type && !accepted {
            assert_eq!(request.question, LinkQuestion::Definition);
            self.required.lock().unwrap().push(request.token.clone());
        }
    }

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
    assert_eq!(
        links.required.lock().unwrap().as_slice(),
        [at(app, "Port", 1)]
    );
    links.required.lock().unwrap().clear();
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
    assert!(links.required.lock().unwrap().is_empty());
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

#[test]
fn static_import_and_qualified_reference_use_the_written_owner() {
    let api = "package api; class Factory extends Parent { static class Inner {} }";
    let files = [
        source("one/Factory.java", api),
        source("two/Factory.java", api),
        source("api/Parent.java", "package api; class Parent { static void open() {} }"),
        source("app/App.java", "package app; import static api.Factory.open;\nimport api.Factory.*;\nclass App { api.Factory.Inner field; }"),
    ];
    let app = &files[3];
    let mut links = Links::default();
    links
        .definitions
        .insert(at(app, "open", 0), at(&files[2], "Parent", 0));
    links
        .definitions
        .insert(at(app, "Factory", 1), at(&files[1], "Factory", 0));
    assert_eq!(indexed(&files, &links), extract(files.to_vec()));
    links
        .definitions
        .insert(at(app, "Factory", 0), at(&files[1], "Factory", 0));
    links
        .definitions
        .insert(at(app, "Inner", 0), at(&files[1], "Inner", 0));
    let facts = indexed(&files, &links);
    let files: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| edge.to_file.as_deref())
        .collect();
    let expected = Some(Path::new("two/Factory.java"));
    assert_eq!(files, [expected, None, expected]);
}

#[test]
fn a_project_service_overrides_a_plain_name_before_lombok_or_field_filtering() {
    let files = [
        source("api/Duration.java","package api; public class Duration {}"),
        source("app/App.java","package app; @RequiredArgsConstructor class App { final Duration timer; @Inject List<Duration> clocks; App(Duration value, String title) {} }"),
    ];
    let mut links = Links::default();
    for at_use in 0..3 {
        links.definitions.insert(
            at(&files[1], "Duration", at_use),
            at(&files[0], "Duration", 0),
        );
    }
    let plain = extract(files.to_vec());
    assert_eq!(plain.injections.len(), 1);
    assert_eq!(plain.injections[0].collaborator_count, 0);
    let facts = indexed(&files, &links);
    let labels: Vec<_> = facts
        .injections
        .iter()
        .flat_map(|i| &i.collaborators)
        .collect();
    assert_eq!(labels, ["Duration", "Duration", "List<Duration>"]);
}

#[test]
fn a_verified_star_import_displaces_only_a_guess() {
    let files = [
        source("one/Port.java", "package one; public interface Port {}"),
        source("two/Port.java", "package two; public interface Port {}"),
        source(
            "App.java",
            "package app; import one.*; import two.*; class App implements Port {}",
        ),
        source(
            "Order.java",
            "package app; import one.Port; import two.*; class Order implements Port {}",
        ),
    ];
    let mut links = Links::default();
    let _ = indexed(&files, &links);
    assert_eq!(
        links.required.lock().unwrap().as_slice(),
        [at(&files[2], "Port", 0)]
    );
    links.required.lock().unwrap().clear();
    for file in &files[2..] {
        let end = usize::from(file.relative_path.ends_with("Order.java"));
        links
            .definitions
            .insert(at(file, "Port", end), at(&files[1], "Port", 0));
    }
    let facts = indexed(&files, &links);
    assert!(links.required.lock().unwrap().is_empty());
    assert!(facts.implementations[0]
        .contract
        .as_str()
        .contains("two.Port"));
    assert!(facts.implementations[1]
        .contract
        .as_str()
        .contains("one.Port"));
}
