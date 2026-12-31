use super::*;

/// The alias declarations and RHS spans observed with scip-python 0.6.8.
#[test]
fn follows_module_aliases_in_bases_abc_registrations_and_annotations() {
    let model = source(
        "src/model.py",
        "class Port(ABC): pass\nclass Plan(Enum): pass\nclass Service: pass",
    );
    let app = source(
        "src/app.py",
        r#"from model import Port as API, Plan as Tier, Service
Alias = API
Parent: TypeAlias = Alias
Fee = Tier
Client = Service
class Impl(Parent): pass
Parent.register(Client)
class Worker:
    def __init__(self, one: Fee, two: list["Fee"], dep: Client): pass"#,
    );
    let mut links = Links::default();
    let nth = |name: &str, n| {
        let start = app.contents.match_indices(name).nth(n).unwrap().0;
        Site::new(&app.relative_path, start..start + name.len())
    };
    for (use_name, target) in [("API", "Port"), ("Tier", "Plan"), ("Service", "Service")] {
        links
            .definitions
            .insert(token(&app, use_name), token(&model, target));
    }
    for (name, n) in [
        ("Alias", 2),
        ("Parent", 1),
        ("Parent", 2),
        ("Fee", 1),
        ("Fee", 2),
        ("Client", 1),
        ("Client", 2),
    ] {
        links.definitions.insert(nth(name, n), nth(name, 0));
    }
    let cx = project(vec![model, app]);
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert!(original.implementations.is_empty());
    assert_eq!(original.injections[0].collaborator_count, 3);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.implementations.len(), 2);
    assert!(facts
        .implementations
        .iter()
        .all(|item| item.contract == facts.types[0].id));
    assert_eq!(facts.implementations[1].implementor, facts.types[2].id);
    assert_eq!(facts.injections[0].collaborators, ["Client"]);
}

#[test]
fn rejects_unstable_and_transformed_aliases() {
    for decl in [
        "Alias = Plan\nAlias = service",
        "Alias = Plan()",
        "Alias = Plan[int]",
        "if test:\n    Alias = Plan",
        "Alias = Plan\ndel Alias",
    ] {
        let model = source("src/model.py", "class Plan(Enum): pass");
        let app = source(
            "src/app.py",
            &format!("{decl}\nclass Worker:\n    def __init__(self, cfg: Alias): pass"),
        );
        let first = app.contents.find("Alias").unwrap();
        let mut links = Links::default();
        links
            .definitions
            .insert(token(&app, "Plan"), token(&model, "Plan"));
        links.definitions.insert(
            token(&app, "Alias"),
            Site::new(&app.relative_path, first..first + 5),
        );
        let facts = indexed(&project(vec![model, app]), &links);
        assert_eq!(facts.injections[0].collaborators, ["Alias"], "{decl}");
    }
}

#[test]
fn only_a_direct_module_can_use_the_whole_rename_span() {
    let app = source("src/app.py", "from account import second as helper");
    let target = source("src/generated/account/second.py", "");
    let wrong = source("src/generated/account/other.py", "");
    let mut links = Links::default();
    links.modules.insert(
        token(&app, "second as helper"),
        target.relative_path.clone(),
    );
    let cx = project(vec![app.clone(), target, wrong]);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.edges.len(), 1);
    assert_eq!(
        facts.edges[0].to_file,
        Some(cx.files[1].relative_path.clone())
    );
    links
        .modules
        .insert(token(&app, "second"), cx.files[2].relative_path.clone());
    assert!(indexed(&cx, &links).edges.is_empty());
}

#[test]
fn pep695_aliases_use_the_same_verified_rhs_as_assignments() {
    let model = source("src/model.py", "class Plan(Enum): pass");
    let app = source(
        "src/app.py",
        "from model import Plan\ntype Cost = Plan\nclass Worker:\n    def __init__(self, cfg: Cost): pass",
    );
    let mut links = Links::default();
    let start = app.contents.find("Cost").unwrap();
    links
        .definitions
        .insert(token(&app, "Plan"), token(&model, "Plan"));
    links.definitions.insert(
        token(&app, "Cost"),
        Site::new(&app.relative_path, start..start + 4),
    );
    let facts = indexed(&project(vec![model, app]), &links);
    assert_eq!(facts.injections[0].collaborator_count, 0);
}

#[test]
fn a_missing_local_alias_still_requests_the_proof_but_an_external_one_does_not() {
    use archmonitor_plugin_api::{Candidates, LinkRequest, LinkUse};
    use std::sync::Mutex;
    #[derive(Default)]
    struct Missing(Mutex<Vec<Site>>);
    impl SourceLinks for Missing {
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            Vec::new()
        }
        fn project_data(&self, token: &Site) -> Option<Site> {
            self.0.lock().unwrap().push(token.clone());
            None
        }
        fn probe(&self, request: LinkRequest<'_>) -> Candidates {
            if request.local && request.consumer == LinkUse::Type {
                self.0.lock().unwrap().push(request.token.clone());
            }
            Candidates::default()
        }
    }
    let model = source("src/model.py", "class Port(ABC): pass");
    let library = source("src/lib.py", "from model import Port as API\nPublic = API");
    let exports = source("src/exports.py", "from lib import Public as API");
    let app = source(
        "src/app.py",
        "from model import Port as API
from other import Thing
from exports import API as Visible
from lib import Public as Hidden
Hidden = Thing
Base = API
Foreign = Thing
class Impl(Base, Foreign): pass
class Other(Visible, Hidden): pass
class Worker:
    def __init__(self, val: list['Visible'], other: Hidden): pass",
    );
    let base = token(&app, "Base");
    let at = app.contents.find("Other(Visible").unwrap() + 6;
    let visible = Site::new(&app.relative_path, at..at + 7);
    let quoted = token(&app, "Visible");
    let cx = project(vec![model, app, exports, library]);
    let links = Missing::default();
    let facts = PythonFrontend
        .extract_with_links(&cx, &cx.files, &links)
        .unwrap();
    assert!(facts.implementations.is_empty());
    assert_eq!(links.0.into_inner().unwrap(), [base, visible, quoted]);
}

#[test]
fn conflicting_module_occurrences_each_finish_once_and_only_one_is_required() {
    use archmonitor_plugin_api::LinkRequest;
    use std::sync::Mutex;
    #[derive(Default)]
    struct Report {
        answers: HashMap<Site, PathBuf>,
        finished: Mutex<Vec<(Site, bool, bool)>>,
    }
    impl SourceLinks for Report {
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn module_file(&self, site: &Site) -> Option<PathBuf> {
            self.answers.get(site).cloned()
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            Vec::new()
        }
        fn finish(&self, query: LinkRequest<'_>, accepted: bool) {
            self.finished
                .lock()
                .unwrap()
                .push((query.token.clone(), query.local, accepted));
        }
    }
    let app = source("src/app.py", "import model as mod");
    let first = source("src/model.py", "");
    let second = source("other/model.py", "");
    let mut links = Report::default();
    let raw = token(&app, "model");
    let alias = token(&app, "mod");
    let full = token(&app, "model as mod");
    links
        .answers
        .insert(alias.clone(), first.relative_path.clone());
    links
        .answers
        .insert(full.clone(), second.relative_path.clone());
    let mut cx = project(vec![app, first, second]);
    cx.roots.push("other".into());
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    let facts = PythonFrontend
        .extract_with_links(&cx, &cx.files, &links)
        .unwrap();
    assert_eq!(facts, original);
    assert_eq!(
        links.finished.into_inner().unwrap(),
        [
            (raw, false, false),
            (full, true, false),
            (alias, false, false)
        ]
    );
}
