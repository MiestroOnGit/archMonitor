mod common;

use archmonitor_plugin_api::{slash_path, LanguageFrontend, LanguageId, TypeKind};
use common::{extract, source};
use lang_csharp::CSharpFrontend;

fn type_named<'a>(
    facts: &'a archmonitor_plugin_api::LanguageFacts,
    name: &str,
) -> &'a archmonitor_plugin_api::TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.name == name || ty.qualified_name == name)
        .unwrap_or_else(|| panic!("missing type {name} in {:?}", facts.types))
}

#[test]
fn extracts_function_metrics() {
    let facts = extract(vec![source(
        "src/App.cs",
        "class App { int Work(int n) { if (n > 0 && n < 3) { return n; } return 0; } }",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "Work")
        .expect("Work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

#[test]
fn frontend_identity() {
    let frontend = CSharpFrontend;
    assert_eq!(frontend.id(), LanguageId::csharp());
    assert_eq!(frontend.file_extensions(), &["cs"]);
}

#[test]
fn extracts_namespaces_and_global_namespace() {
    let facts = extract(vec![
        source(
            "src/Com/Example/Api/Greeter.cs",
            "namespace Com.Example.Api;\npublic interface Greeter {}\n",
        ),
        source("Loose.cs", "public class Loose {}\n"),
    ]);

    let api = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "Com.Example.Api")
        .expect("api namespace");
    assert_eq!(api.id.as_str(), "csharp:Com.Example.Api");
    assert_eq!(
        api.parent.as_ref().map(|id| id.as_str()),
        Some("csharp:Com.Example")
    );
    assert!(facts.packages.iter().any(|pkg| pkg.name == "Com.Example"));
    assert!(facts.packages.iter().any(|pkg| pkg.name == "Com"));

    let global = facts
        .packages
        .iter()
        .find(|pkg| pkg.name.is_empty())
        .expect("global namespace");
    assert_eq!(global.id.as_str(), "csharp:");
    assert!(global
        .files
        .iter()
        .any(|path| slash_path(path) == "Loose.cs"));

    let greeter = type_named(&facts, "Greeter");
    assert_eq!(greeter.kind, TypeKind::Interface);
    assert!(greeter.is_contract);
    assert!(!greeter.is_concrete);
    assert_eq!(greeter.qualified_name, "Com.Example.Api.Greeter");
}

#[test]
fn extracts_block_and_multiple_namespaces() {
    let facts = extract(vec![source(
        "src/Multi.cs",
        r#"
namespace Com.Example.Api
{
    public interface Greeter {}
}
namespace Com.Example.App
{
    public class App {}
}
"#,
    )]);

    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "Com.Example.Api"));
    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "Com.Example.App"));
    assert_eq!(
        type_named(&facts, "Greeter").qualified_name,
        "Com.Example.Api.Greeter"
    );
    assert_eq!(
        type_named(&facts, "App").qualified_name,
        "Com.Example.App.App"
    );
}
