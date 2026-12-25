//! What a package is called that no code is in yet.

use super::names::forbid;
use super::Project;
use predicates::str::contains;
use std::fs;

#[test]
fn a_file_that_adds_to_a_library_does_not_name_the_packages_beside_it() {
    let library = "namespace Microsoft.Extensions.DependencyInjection;\nclass E {}\n";
    let whole = Project::new(&[
        (
            "src/Acme.Shop/Program.cs",
            "namespace Acme.Shop;\nclass P {}\n",
        ),
        (
            "src/Acme.Shop/Domain/D.cs",
            "namespace Acme.Shop.Domain;\nclass D {}\n",
        ),
        (
            "src/Acme.Shop/Controllers/C.cs",
            "namespace Acme.Shop.Controllers;\nclass C {}\n",
        ),
        ("src/Acme.Shop/Extensions.cs", library),
    ]);
    forbid(&whole, "Acme.Shop**", "Acme.Shop.Controllers");
    for (new, name) in [
        ("src/Acme.Shop/Infra", "Acme.Shop.Infra"),
        ("src/Acme.Shop/New.cs", "Acme.Shop"),
    ] {
        whole
            .run(&["allows", new, "Controllers"])
            .code(1)
            .stdout(contains(format!("package {name} is forbidden")));
    }

    // The names do not follow the directories here.
    let other = Project::new(&[
        ("src/Api/A.cs", "namespace Acme.Shop.Api;\nclass A {}\n"),
        ("src/Web/Startup.cs", "namespace Acme.Portal;\nclass S {}\n"),
        ("src/Web/Extensions.cs", library),
    ]);
    forbid(&other, "Acme.Portal**", "Acme.Shop.Api");
    for (new, name) in [
        ("src/Web/Models", "Acme.Portal.Models"),
        ("src/Web/New.cs", "Acme.Portal"),
    ] {
        other
            .run(&["allows", new, "Acme.Shop.Api"])
            .code(1)
            .stdout(contains(format!("package {name} is forbidden")));
    }
}

/// Its packages have dots in their names, and lie in directories.
#[cfg(unix)]
const PLUGIN: &str = r#"#!/bin/sh
cat >/dev/null
echo '{"protocol_version":1,"file_extensions":["demo"],"facts":{"language":"demo","packages":[
{"id":"demo:app.core","language":"demo","name":"app.core","path":"src/core","parent":null,"files":["src/core/a.demo"]},
{"id":"demo:app.api","language":"demo","name":"app.api","path":"src/api","parent":null,"files":["src/api/b.demo"]}
],"types":[],"edges":[],"implementations":[],"injections":[],"unresolved":[],"diagnostics":[]}}'
"#;

#[cfg(unix)]
#[test]
fn a_new_file_in_a_directory_of_a_plugin_language_belongs_to_the_package_there() {
    use assert_cmd::cargo::cargo_bin_cmd;
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    let project = Project::new(&[
        ("src/core/a.demo", ""),
        ("src/api/b.demo", ""),
        ("bin/archmonitor-plugin-demo", PLUGIN),
    ]);
    forbid(&project, "app.core", "app.api");
    let root = project.0.path();
    let plugin = root.join("bin/archmonitor-plugin-demo");
    fs::set_permissions(plugin, fs::Permissions::from_mode(0o755)).unwrap();
    let mut places = vec![root.join("bin")];
    places.extend(env::split_paths(&env::var_os("PATH").unwrap()));
    let path = env::join_paths(places).unwrap();
    for (directory, new) in [(".", "src/core/new.demo"), ("src/core", "new.demo")] {
        let mut command = cargo_bin_cmd!("archmonitor");
        command
            .env("PATH", &path)
            .current_dir(root.join(directory))
            .args(["allows", new, "src/api"]);
        command.assert().code(1).stdout(contains(
            "package app.core is forbidden from depending on package app.api",
        ));
    }
    // Only the plugin knows the name of a new package.
    let mut command = cargo_bin_cmd!("archmonitor");
    command.env("PATH", &path).current_dir(root);
    command.args(["allows", "src/core/sub/new.demo", "src/api"]);
    let message = "nothing tells what a new package in src/core/sub will be called";
    command.assert().code(2).stderr(contains(message));
}
