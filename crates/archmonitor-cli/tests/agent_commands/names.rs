//! What the names and paths in a question to `allows` stand for.

use super::Project;
use predicates::str::contains;
use std::fs;

const FORBIDDEN: &str = "\
version: 1
severity: error
rules:
  forbidden_dependencies:
    forbidden: [{ from: FROM, to: TO }]
";

fn forbid(project: &Project, from: &str, to: &str) {
    let rules = FORBIDDEN.replace("FROM", from).replace("TO", to);
    project.write("archmonitor.yaml", &rules);
}

#[test]
fn a_new_package_gets_the_name_that_its_language_would_give_it() {
    let java = Project::new(&[
        ("src/com/x/api/A.java", "package com.x.api;\nclass A {}\n"),
        (
            "src/com/x/domain/B.java",
            "package com.x.domain;\nclass B {}\n",
        ),
    ]);
    let no = |project: &Project, args: [&str; 2], message: &str| {
        let args = ["allows", args[0], args[1]];
        project.run(&args).code(1).stdout(contains(message));
    };
    let message = "package com.x.domain.orders may not depend on package com.x.api";
    no(&java, ["src/com/x/domain/orders", "api"], message);
    no(&java, ["src/com/x/domain/orders/New.java", "api"], message);

    let rust = Project::new(&[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "mod api;\nmod domain;\n"),
        ("src/api.rs", ""),
        ("src/domain/mod.rs", ""),
    ]);
    let message = "package shop::domain::orders may not depend on package shop::api";
    no(&rust, ["src/domain/orders.rs", "api"], message);
    no(&rust, ["src/domain/orders", "src/api.rs"], message);
    let message = "package shop::domain may not depend on package shop::api::forms";
    no(&rust, ["src/domain", "src/api/forms/mod.rs"], message);
}

#[test]
fn java_packages_go_by_name() {
    let project = Project::new(&[
        ("src/com/x/api/A.java", "package com.x.api;\nclass A {}\n"),
        (
            "src/com/x/domain/B.java",
            "package com.x.domain;\nclass B {}\n",
        ),
    ]);
    for (from, to) in [
        ("com.x.domain", "com.x.api"),
        ("domain", "api"),
        ("src/com/x/domain/B.java", "src/com/x/api/A.java"),
    ] {
        project.run(&["allows", from, to]).code(1).stdout(contains(
            "package com.x.domain may not depend on package com.x.api",
        ));
    }
}

#[test]
fn directories_can_leave_out_the_start_of_the_package_names() {
    let kotlin = Project::new(&[
        ("src/main/kotlin/api/A.kt", "package com.acme.app.api\n"),
        (
            "src/main/kotlin/domain/D.kt",
            "package com.acme.app.domain\n",
        ),
    ]);
    forbid(&kotlin, "com.acme.app.domain**", "com.acme.app.infra**");
    for new in ["src/main/kotlin/infra", "src/main/kotlin/infra/db/New.kt"] {
        kotlin
            .run(&["allows", "com.acme.app.domain", new])
            .code(1)
            .stdout(contains(
            "package com.acme.app.domain is forbidden from depending on package com.acme.app.infra",
        ));
    }

    let csharp = Project::new(&[
        ("src/Api/A.cs", "namespace Acme.Shop.Api;\nclass A {}\n"),
        (
            "src/Domain/D.cs",
            "namespace Acme.Shop.Domain;\nclass D {}\n",
        ),
    ]);
    forbid(&csharp, "Acme.Shop.Infra", "Acme.Shop.Api");
    csharp
        .run(&["allows", "src/Infra", "Acme.Shop.Api"])
        .code(1)
        .stdout(contains("no: Acme.Shop.Infra may not use Acme.Shop.Api"));
}

#[test]
fn code_without_a_namespace_does_not_name_the_packages_beside_it() {
    let project = Project::new(&[
        ("src/Acme.Shop/Program.cs", "class Program {}\n"),
        (
            "src/Acme.Shop/Controllers/C.cs",
            "namespace Acme.Shop.Controllers;\nclass C {}\n",
        ),
    ]);
    forbid(&project, "Acme.Shop.Infra", "Acme.Shop.Controllers");
    project
        .run(&["allows", "src/Acme.Shop/Infra", "Controllers"])
        .code(1)
        .stdout(contains(
            "no: Acme.Shop.Infra may not use Acme.Shop.Controllers",
        ));
}

#[test]
fn a_name_stays_a_name_in_a_subdirectory() {
    let python = Project::new(&[("src/a/x/api/p.py", ""), ("src/b/domain/p.py", "")]);
    forbid(&python, "src/a/x/api", "src/b/domain");
    for directory in [".", "src", "src/b"] {
        python
            .run_in(directory, &["allows", "x/api", "domain"])
            .code(1)
            .stdout(contains("no: src/a/x/api may not use src/b/domain"));
    }

    let java = Project::new(&[
        ("src/com/x/js/A.java", "package com.x.js;\nclass A {}\n"),
        ("src/com/x/api/B.java", "package com.x.api;\nclass B {}\n"),
    ]);
    forbid(&java, "com.x.js", "com.x.api");
    for directory in [".", "src"] {
        java.run_in(directory, &["allows", "com.x.js", "com.x.api"])
            .code(1)
            .stdout(contains("no: com.x.js may not use com.x.api"));
        java.run_in(directory, &["allows", "com.y.js", "com.x.api"])
            .code(2)
            .stderr(contains("no package or file is called 'com.y.js'"));
    }
}

#[cfg(unix)]
#[test]
fn a_source_root_can_be_a_link() {
    let project = Project::new(&[
        ("packages/app/a.py", ""),
        ("packages/app/sub/b.py", ""),
        (
            "archmonitor.yaml",
            "version: 1\nroots: [app]\nrules:\n  max_function_lines: 10\n",
        ),
    ]);
    std::os::unix::fs::symlink("packages/app", project.0.path().join("app")).unwrap();
    for path in ["app/a.py", "app/new.py"] {
        project
            .run(&["rules", "--active", path])
            .success()
            .stdout(contains(format!("{path} (python)")));
    }
    project
        .run(&["allows", "app/new.py", "app/sub"])
        .success()
        .stdout(contains("yes: app/new.py may use app/sub"));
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
}
