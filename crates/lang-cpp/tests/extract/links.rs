//! The file, class and enum references emitted by scip-clang 0.4.3.

use super::source;
use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, Site, SourceLinks};
use lang_cpp::CppFrontend;
use std::path::{Path, PathBuf};

const API: &str =
    "namespace api { enum class Plan { A }; struct Port { virtual void charge() = 0; }; }\n";
const OTHER: &str = "namespace other { struct Plan {}; struct Port {}; }\n";
const PAY: &str = r#"#include <api.hpp>
#include "../other/api.hpp"
using Alias = api::Port;
struct Pay : Alias { Pay(api::Plan o, other::Plan p) {} void charge() override {} };
"#;

fn declaration(file: &str, source: &str, name: &str) -> Site {
    let start = source.find(name).unwrap();
    Site::new(Path::new(file), start..start + name.len())
}

fn api(name: &str) -> Site {
    declaration("api/api.hpp", API, name)
}

struct Links;

impl SourceLinks for Links {
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        assert_eq!(*site, Site::new(Path::new("app/pay.cpp"), 9..18));
        Some("api/api.hpp".into())
    }

    fn definition(&self, site: &Site) -> Option<Site> {
        if site.file == Path::new("app/bases.cpp") {
            return Some(api("Port"));
        }
        match &PAY[site.bytes.clone()] {
            "Alias" => Some(declaration("app/pay.cpp", PAY, "Alias")),
            "Plan" if PAY[..site.bytes.start].ends_with("api::") => Some(api("Plan")),
            "Plan" => Some(declaration("other/api.hpp", OTHER, "Plan")),
            _ => None,
        }
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        assert_eq!(*site, declaration("app/pay.cpp", PAY, "Pay"));
        vec![
            api("Port"),
            api("Port"),
            api("charge"),
            api("Plan"),
            site.clone(),
        ]
    }
}

fn project(file: &str, code: &str) -> ExtractContext {
    ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files: vec![
            source("api/api.hpp", API),
            source("other/api.hpp", OTHER),
            source(file, code),
        ],
        with_tests: false,
    }
}

#[test]
fn resolves_project_header_base_alias_and_enum_parameter_before_filtering() {
    let cx = project("app/pay.cpp", PAY);
    let plain = CppFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(plain.unresolved[0].target, "api.hpp");
    assert!(plain.implementations.is_empty());
    assert_eq!(plain.injections[0].collaborator_count, 2);
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Links)
        .unwrap();
    assert!(facts.unresolved.is_empty());
    assert_eq!(
        facts.edges[0].to_file.as_deref(),
        Some(Path::new("api/api.hpp"))
    );
    assert_eq!(facts.implementations.len(), 1);
    let base = &facts.implementations[0].contract;
    assert!(facts
        .types
        .iter()
        .any(|ty| &ty.id == base && ty.qualified_name == "api::Port"));
    assert_eq!(facts.injections[0].collaborators, ["other::Plan"]);
    assert_eq!(facts.injections[0].collaborator_count, 1);
}

#[test]
fn a_definition_resolves_an_ambiguous_base_and_a_qualified_source_binding_wins() {
    let code = "namespace api { struct A : Port {}; }\nstruct B : other::Port {};\n";
    let cx = project("app/bases.cpp", code);
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Links)
        .unwrap();
    let contract = |i: usize| &facts.implementations[i].contract;
    let name = |i| {
        facts
            .types
            .iter()
            .find(|ty| &ty.id == contract(i))
            .unwrap()
            .qualified_name
            .as_str()
    };
    assert_eq!(name(0), "api::Port");
    assert_eq!(name(1), "other::Port");
}

const ALIASES: &str = "using Opt = api::Plan;
typedef Opt Settings;
using Remote = other::Plan;
struct App { App(Opt o, Settings choice, Remote svc) {} };";

struct Aliases;

impl SourceLinks for Aliases {
    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        None
    }

    fn definition(&self, site: &Site) -> Option<Site> {
        match &ALIASES[site.bytes.clone()] {
            "Plan" if ALIASES[..site.bytes.start].ends_with("api::") => Some(api("Plan")),
            "Plan" => Some(declaration("other/api.hpp", OTHER, "Plan")),
            name @ ("Opt" | "Settings" | "Remote") => {
                Some(declaration("app/pay.cpp", ALIASES, name))
            }
            _ => None,
        }
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        Vec::new()
    }
}

#[test]
fn using_and_typedef_can_refer_to_an_enum_or_a_service() {
    let cx = project("app/pay.cpp", ALIASES);
    let plain = CppFrontend.extract(&cx, &cx.files).unwrap();
    assert_eq!(plain.injections[0].collaborator_count, 3);
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Aliases)
        .unwrap();
    assert_eq!(facts.injections[0].collaborators, ["Remote"]);
}

#[test]
fn each_alias_selects_its_base_and_the_constructor_uses_its_owner_token() {
    const APP: &str = "struct string {}; using A = api::Port; using B = other::Port;
struct Both : A, B {};
namespace other { Port::Port(api::Plan p, string s) {} }";
    let cx = project("app/main.cpp", APP);
    struct Sites;
    impl SourceLinks for Sites {
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
        fn definition(&self, site: &Site) -> Option<Site> {
            let text = &APP[site.bytes.clone()];
            let left = &APP[..site.bytes.start];
            match text {
                "A" | "B" | "string" => Some(declaration("app/main.cpp", APP, text)),
                "Port" if left.ends_with("api::") => Some(api(text)),
                "Port" if left.ends_with("other::") || left.ends_with("other { ") => {
                    Some(declaration("other/api.hpp", OTHER, text))
                }
                _ => None,
            }
        }
    }
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Sites)
        .unwrap();
    let owner = facts
        .types
        .iter()
        .find(|ty| ty.qualified_name == "other::Port")
        .unwrap();
    assert_eq!(facts.implementations.len(), 2);
    assert_eq!(facts.injections.len(), 1);
    assert_eq!(facts.injections[0].type_id, owner.id);
    assert_eq!(facts.injections[0].collaborators, ["api::Plan", "string"]);
}

#[test]
fn an_alias_can_hide_an_unrelated_single_suffix() {
    const APP: &str = "namespace stale { struct Alias {}; }
using Alias = api::Port;
struct Pay : Alias { void charge() override {} };";
    let cx = project("app/main.cpp", APP);
    struct Sites;
    impl SourceLinks for Sites {
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
        fn definition(&self, site: &Site) -> Option<Site> {
            match &APP[site.bytes.clone()] {
                "Port" => Some(api("Port")),
                "Alias" => {
                    let start = APP.find("Alias =").unwrap();
                    Some(Site::new(Path::new("app/main.cpp"), start..start + 5))
                }
                _ => None,
            }
        }
    }
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Sites)
        .unwrap();
    assert!(facts.implementations[0]
        .contract
        .as_str()
        .contains("api::Port"));
}

#[test]
fn a_lone_relationship_cannot_identify_either_of_two_unresolved_aliases() {
    let cx = project("app/main.cpp", "struct App : Remote, Other {};");
    struct Partial;
    impl SourceLinks for Partial {
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            None
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![api("Port")]
        }
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
    }
    let facts = CppFrontend
        .extract_with_links(&cx, &cx.files, &Partial)
        .unwrap();
    assert!(facts.implementations.is_empty());
}
