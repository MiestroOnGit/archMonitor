use super::{edges, extract, extract_with, implementors, pair, Site, SourceLinks};
use std::path::{Path, PathBuf};

const BASE: &str = "package repo\ntype Base struct{}\nfunc (Base) Submit() {}\n";
const TIME: &str = "package repo\ntype Time struct{}\n";
const APP: &str = r#"package api
import time "example.org/shop/impl/v2"
type Sender interface{ Submit() }
type Client struct{ time.Base }
var _ Sender = (*time.Base)(nil)
func NewClient(t time.Time) Client { return Client{} }
"#;

fn site(path: &str, source: &str, name: &str) -> Site {
    let start = source.find(name).unwrap();
    Site::new(Path::new(path), start..start + name.len())
}

struct Links {
    import: Site,
    targets: Vec<Site>,
}
impl SourceLinks for Links {
    fn definition(&self, name: &Site) -> Option<Site> {
        (name == &site("api/api.go", APP, "Time")).then(|| site("impl/time.go", TIME, "Time"))
    }

    fn declarations(&self, path: &Site) -> Vec<Site> {
        assert_eq!(path, &self.import);
        self.targets.clone()
    }

    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        panic!("the import names a package")
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        Vec::new()
    }
}

#[test]
fn package_clauses_identify_one_import_even_when_the_path_has_a_version_suffix() {
    let files = [
        ("impl/base.go", BASE),
        ("impl/time.go", TIME),
        ("api/api.go", APP),
        ("other/base.go", BASE),
    ];
    let plain = extract(&files);
    let mut links = Links {
        import: site("api/api.go", APP, "example.org/shop/impl/v2"),
        targets: vec![
            site("impl/base.go", BASE, "repo"),
            site("impl/time.go", TIME, "repo"),
        ],
    };
    let facts = extract_with("", &files, Some(&links));
    assert!(plain.edges.is_empty());
    assert_eq!(edges(&facts), [pair("api", "impl")]);
    assert!(facts.edges[0].to_file.is_none());
    assert!(implementors(&facts, "api.Sender").contains(&"api.Client".to_string()));
    assert!(plain.injections[0].collaborators.is_empty());
    assert_eq!(facts.injections[0].collaborators, ["time.Time"]);
    links.targets.push(site("other/base.go", BASE, "repo"));
    assert!(extract_with("", &files, Some(&links)).edges.is_empty());
    links.targets = vec![site("impl/base.go", BASE, "Base")];
    assert!(extract_with("", &files, Some(&links)).edges.is_empty());
}

#[test]
fn blank_and_dot_imports_can_refer_to_a_local_package() {
    for name in ["_", "."] {
        let app = format!("package api\nimport {name} `shop/v2`\n");
        let files = [("api/api.go", app.as_str()), ("impl/base.go", BASE)];
        let links = Links {
            import: site("api/api.go", &app, "shop/v2"),
            targets: vec![site("impl/base.go", BASE, "repo")],
        };
        let facts = extract_with("", &files, Some(&links));
        assert_eq!(edges(&facts), [pair("api", "impl")]);
    }
}

struct Types(std::collections::HashMap<Site, Site>);

impl SourceLinks for Types {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.0.get(site).cloned()
    }
    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        vec![]
    }
    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        None
    }
}

const A: &str = "package a\ntype Input int\n";
const B: &str = "package b\ntype Input int\n";
const USE: &str = "app/shop.go";

fn signatures(code: &str) -> Types {
    let mut targets = std::collections::HashMap::new();
    for (label, path, source) in [("a.Input", "a/a.go", A), ("b.Input", "b/b.go", B)] {
        for (at, _) in code.match_indices(label) {
            let token = Site::new(Path::new(USE), at + 2..at + label.len());
            targets.insert(token, site(path, source, "Input"));
        }
    }
    Types(targets)
}

#[test]
fn ordered_types_and_promoted_signatures_require_project_declarations() {
    let code = r#"package app
import "example.com/shop/a"
import "example.com/shop/b"
type Store interface { Record(x, y a.Input) b.Input }
type Good struct{}
func (*Good) Record(x, y a.Input) b.Input { return 0 }
type Child struct{ Good }
type Other struct{}
func (Other) Record(x a.Input, y b.Input) b.Input { return 0 }
type Shadow struct{ Good }
func (Shadow) Record(x,y a.Input) a.Input { return 0 }
"#;
    let files = [
        ("go.mod", super::MODULE),
        ("a/a.go", A),
        ("b/b.go", B),
        (USE, code),
    ];
    assert_eq!(implementors(&extract(&files), "app.Store").len(), 4);
    let mut links = signatures(code);
    let facts = extract_with("", &files, Some(&links));
    assert_eq!(implementors(&facts, "app.Store"), ["app.Child", "app.Good"]);
    let mismatch = code.find("y b.Input").unwrap() + 4;
    links
        .0
        .remove(&Site::new(Path::new(USE), mismatch..mismatch + 5));
    let facts = extract_with("", &files, Some(&links));
    assert_eq!(
        implementors(&facts, "app.Store"),
        ["app.Child", "app.Good", "app.Other"]
    );
}

#[test]
fn argument_wrappers_and_aliases_are_verified_before_narrowing() {
    let code = r#"package app
import "example.com/shop/a"
type Request = a.Input
type Queue interface { Send(...*a.Input) }
type Worker struct{}
func (Worker) Send(...*Request) {}
type Wrong struct{}
func (Wrong) Send([]*a.Input) {}
type Values struct{}
func (*Values) Send(...a.Input) {}
func NewWorker(q Request) Worker { return Worker{} }
"#;
    let files = [("go.mod", super::MODULE), ("a/a.go", A), (USE, code)];
    let mut links = signatures(code);
    for (start, _) in code.match_indices("Request").skip(1) {
        links.0.insert(
            Site::new(Path::new(USE), start..start + 7),
            site(USE, code, "Request"),
        );
    }
    let facts = extract_with("", &files, Some(&links));
    assert_eq!(implementors(&facts, "app.Queue"), ["app.Worker"]);
    assert_eq!(facts.injections[0].collaborator_count, 0);
    links.0.remove(&site(USE, code, "Input"));
    assert_eq!(
        extract_with("", &files, Some(&links)).injections[0].collaborators,
        ["Request"]
    );
}

#[test]
fn only_possible_local_method_matches_request_strict_type_links() {
    use archmonitor_plugin_api::{Candidates, LinkQuestion, LinkRequest, LinkUse};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Required(Mutex<Vec<Site>>);
    impl SourceLinks for Required {
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn probe(&self, request: LinkRequest<'_>) -> Candidates {
            if request.local {
                assert_eq!(request.consumer, LinkUse::Type);
                assert_eq!(request.question, LinkQuestion::Definition);
                self.0.lock().unwrap().push(request.token.clone());
            }
            Candidates::default()
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
    }
    let code = r#"package app
import "time"
type Instant = time.Time
type Input int
type Sender interface { Send(Input) Instant }
type Good struct{}
func (Good) Send(Input) Instant { return time.Now() }
func (Good) Unrelated(Input) Input { return 0 }
"#;
    let links = Required::default();
    let facts = extract_with("", &[(USE, code)], Some(&links));
    assert_eq!(implementors(&facts, "app.Sender"), ["app.Good"]);
    let mut required = links.0.into_inner().unwrap();
    required.sort_by_key(|site| site.bytes.start);
    let expected = code
        .match_indices("Send(Input)")
        .map(|(at, _)| Site::new(Path::new(USE), at + 5..at + 10))
        .collect::<Vec<_>>();
    assert_eq!(required, expected);
}

#[test]
fn an_occurrence_from_a_different_package_cannot_rule_out_a_method() {
    let code = r#"package app
import "example.com/shop/a"
type Sender interface { Send(a.Input) }
type Good struct{}
func (Good) Send(a.Input) {}
"#;
    let files = [
        ("go.mod", super::MODULE),
        ("a/a.go", A),
        ("b/b.go", B),
        (USE, code),
    ];
    let mut links = signatures(code);
    links
        .0
        .insert(site(USE, code, "Input"), site("b/b.go", B, "Input"));
    assert_eq!(
        implementors(&extract_with("", &files, Some(&links)), "app.Sender"),
        ["app.Good"]
    );
}

#[test]
fn an_alias_to_a_named_value_with_methods_still_counts_as_a_service() {
    let code = r#"package app
type Job int
func (Job) Send() {}
type Runner = Job
type Worker struct{}
func NewWorker(r Runner) Worker { return Worker{} }
"#;
    let mut links = signatures(code);
    for token in ["Job", "Runner"] {
        let at = code.rfind(token).unwrap();
        links.0.insert(
            Site::new(Path::new(USE), at..at + token.len()),
            site(USE, code, token),
        );
    }
    let facts = extract_with("", &[(USE, code)], Some(&links));
    assert_eq!(facts.injections[0].collaborators, ["Runner"]);
}
