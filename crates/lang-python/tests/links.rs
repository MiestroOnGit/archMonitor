use archmonitor_plugin_api::{
    ExtractContext, LanguageFacts, LanguageFrontend, LanguageId, Site, SourceFile, SourceLinks,
};
use lang_python::PythonFrontend;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Links {
    modules: HashMap<Site, PathBuf>,
    definitions: HashMap<Site, Site>,
    targets: HashMap<Site, Vec<Site>>,
}

impl SourceLinks for Links {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.modules.get(site).cloned()
    }

    fn definition(&self, site: &Site) -> Option<Site> {
        self.definitions.get(site).cloned()
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.targets.get(site).cloned().unwrap_or_default()
    }
}

fn source(path: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: Path::new("/project").join(path),
        relative_path: path.into(),
        language: LanguageId::python(),
        contents: contents.to_owned(),
    }
}

fn token(file: &SourceFile, name: &str) -> Site {
    let start = file.contents.rfind(name).unwrap();
    Site::new(&file.relative_path, start..start + name.len())
}

fn project(files: Vec<SourceFile>) -> ExtractContext {
    ExtractContext {
        project_root: "/project".into(),
        roots: vec!["src".into()],
        files,
        with_tests: false,
    }
}

fn indexed(cx: &ExtractContext, links: &Links) -> LanguageFacts {
    PythonFrontend
        .extract_with_links(cx, &cx.files, links)
        .unwrap()
}

#[test]
fn a_file_symbol_can_only_fill_an_unresolved_project_module() {
    let model = source("src/generated/model.py", "class Options: pass");
    let data = source("src/generated/data.py", "value = 1");
    let main = source(
        "src/orders.py",
        "import os
import generated.data
if TYPE_CHECKING:
    from model import Options
import data as other
from .missing import Future",
    );
    let mut links = Links::default();
    for name in ["os", "generated.data", "model"] {
        links
            .modules
            .insert(token(&main, name), model.relative_path.clone());
    }
    links
        .modules
        .insert(token(&main, "data"), data.relative_path.clone());
    links
        .modules
        .insert(token(&main, ".missing"), "unchecked.py".into());
    let cx = project(vec![model, data, main]);
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(original.edges.len(), 1);
    assert_eq!(indexed(&cx, &Links::default()), original);
    let facts = indexed(&cx, &links);
    let edges: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| {
            (
                edge.raw_target.as_str(),
                edge.line,
                edge.to_file.as_deref().unwrap(),
                edge.type_only,
            )
        })
        .collect();
    let model = Path::new("src/generated/model.py");
    let data = Path::new("src/generated/data.py");
    assert_eq!(
        edges,
        [
            ("generated.data", 2, data, false),
            ("model", 4, model, true),
            ("data", 5, data, false)
        ]
    );
    assert_eq!(facts.unresolved.len(), 2);
    assert_eq!(facts.unresolved[0].target, "os");
    assert!(facts.unresolved[0].external);
    assert_eq!(facts.unresolved[1].target, ".missing");
    assert!(!facts.unresolved[1].external);
}

#[test]
fn explicit_and_generated_initializers_resolve_their_own_annotation_tokens() {
    let model = source(
        "src/model.py",
        "from enum import Enum
class Options(Enum):
    item = 1
class Service: pass",
    );
    let app = source(
        "src/app.py",
        r#"from model import Options as Plan
class Pay:
    def __init__(self, raw, a: Log, cfg: Annotated[list[Plan], "π"], b: Log,
                 mode: "Other", cache: Options, retries = 2): pass
@dataclass
class Message:
    plan: Config
    logger: Log"#,
    );
    let mut links = Links::default();
    for name in ["Plan", "Other", "raw", "Config"] {
        links
            .definitions
            .insert(token(&app, name), token(&model, "Options"));
    }
    links
        .definitions
        .insert(token(&app, "Options"), token(&model, "Service"));
    let cx = project(vec![model, app]);
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(indexed(&cx, &Links::default()), original);
    assert_eq!(
        original.injections[0].collaborators,
        ["raw", "Log", "list[Plan]", "Log", "Other"]
    );
    let facts = indexed(&cx, &links);
    assert_eq!(
        facts.injections[0].collaborators,
        ["raw", "Log", "Log", "Options"]
    );
    assert_eq!(facts.injections[0].collaborator_count, 4);
    assert_eq!(facts.injections[1].collaborators, ["Log"]);
    assert_eq!(facts.injections[1].collaborator_count, 1);
}

#[test]
fn linked_bases_contribute_abstract_methods_and_preserve_explicit_bindings() {
    let model = source(
        "src/model.py",
        "from abc import ABC, abstractmethod
class Port(ABC):
    @abstractmethod
    def charge(self): pass
class Other: pass",
    );
    let app = source(
        "src/app.py",
        "from model import Port as Payable
class Direct(Payable):
    def charge(self): pass
class Published: pass
class Partial(api.Published[int]): pass
class Full(Alias):
    def charge(self): pass",
    );
    let mut links = Links::default();
    let port = token(&model, "Port");
    let other = token(&model, "Other");
    links
        .definitions
        .insert(token(&app, "Payable"), other.clone());
    links
        .targets
        .insert(token(&app, "Direct"), vec![other.clone()]);
    links
        .definitions
        .insert(token(&app, "Published"), port.clone());
    links.targets.insert(
        token(&app, "Full"),
        vec![
            port.clone(),
            token(&model, "charge"),
            token(&app, "Full"),
            port,
        ],
    );
    links.targets.insert(token(&app, "charge"), vec![other]);
    let cx = project(vec![model, app]);
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(original.implementations.len(), 2);
    assert!(original.types[4].is_concrete);
    assert_eq!(indexed(&cx, &Links::default()), original);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.implementations.len(), 3);
    assert!(facts
        .implementations
        .iter()
        .all(|pair| pair.contract == facts.types[0].id));
    assert!(facts.types[2].is_concrete);
    assert!(facts.types[4].is_contract);
    assert!(facts.types[5].is_concrete);
}

#[test]
fn a_link_can_choose_between_roots_and_resolve_a_missing_sibling() {
    let one = source("src/account/first.py", "");
    let two = source("other/account/first.py", "");
    let three = source("src/generated/account/second.py", "");
    let app = source(
        "src/app.py",
        "from account import first, second as helper\n",
    );
    let mut links = Links::default();
    links
        .modules
        .insert(token(&app, "first"), two.relative_path.clone());
    links
        .modules
        .insert(token(&app, "second"), three.relative_path.clone());
    let mut cx = project(vec![one, two, three, app]);
    cx.roots.push("other".into());
    let plain = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(plain.edges.len(), 1);
    assert_eq!(
        plain.edges[0].to_file,
        Some(cx.files[0].relative_path.clone())
    );
    let facts = indexed(&cx, &links);
    assert_eq!(facts.edges.len(), 2);
    assert_eq!(
        facts.edges[0].to_file,
        Some(cx.files[1].relative_path.clone())
    );
    assert_eq!(
        facts.edges[1].to_file,
        Some(cx.files[2].relative_path.clone())
    );
}

#[test]
fn virtual_subclasses_and_inner_quotes_use_their_original_tokens() {
    let model = source(
        "src/model.py",
        "class Port(ABC): pass\nclass Client: pass\nclass Settings(Enum): pass\nclass date: pass",
    );
    let app = source(
        "src/app.py",
        r#"Base.register(other.Adapter)
@Contract.register
class Concrete: pass
@dataclass
class Config:
    fee: list["Fee"]
    service: date
    other: list["Unknown"]"#,
    );
    let mut links = Links::default();
    for (use_name, target) in [
        ("Base", "Port"),
        ("Adapter", "Client"),
        ("Contract", "Port"),
        ("Fee", "Settings"),
        ("date", "date"),
    ] {
        links
            .definitions
            .insert(token(&app, use_name), token(&model, target));
    }
    let cx = project(vec![model, app]);
    let original = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(
        original.injections[0].collaborators,
        ["list[Fee]", "list[Unknown]"]
    );
    assert_eq!(indexed(&cx, &Links::default()), original);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.implementations.len(), 2);
    assert_eq!(facts.implementations[0].implementor, facts.types[1].id);
    assert_eq!(facts.implementations[1].implementor, facts.types[4].id);
    assert_eq!(facts.injections[0].collaborators, ["date", "list[Unknown]"]);
}

#[test]
fn an_alias_inside_a_data_field_keeps_its_identity() {
    let model = source("src/model.py", "class Fee(Enum): pass");
    let app = source("src/app.py", "@dataclass\nclass Invoice:\n    cost: list['Rate']\nclass Pay:\n    def __init__(self, input: Invoice): pass");
    let mut links = Links::default();
    links
        .definitions
        .insert(token(&app, "Rate"), token(&model, "Fee"));
    let start = app.contents.find("Invoice").unwrap();
    links.definitions.insert(
        token(&app, "Invoice"),
        Site::new(&app.relative_path, start..start + "Invoice".len()),
    );
    let cx = project(vec![model, app]);
    let plain = PythonFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(plain.injections[1].collaborator_count, 1);
    let facts = indexed(&cx, &links);
    assert_eq!(facts.injections[1].collaborator_count, 0);
}

#[path = "links/aliases.rs"]
mod aliases;
