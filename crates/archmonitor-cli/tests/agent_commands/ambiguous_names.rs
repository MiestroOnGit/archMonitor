//! Names in a question to `allows` that could stand for two things.

use super::names::forbid;
use super::Project;
use predicates::str::contains;

/// One directory for each module, as Gradle and Maven lay them out. The directory of a
/// module has the name of its package and holds no code of its own.
fn modules() -> Project {
    let project = Project::new(&[
        (
            "api/src/main/java/com/x/api/A.java",
            "package com.x.api;\nclass A {}\n",
        ),
        (
            "domain/src/main/java/com/x/domain/D.java",
            "package com.x.domain;\nclass D {}\n",
        ),
    ]);
    forbid(&project, "com.x.domain**", "com.x.api**");
    project
}

#[test]
fn a_package_goes_by_its_name_beside_a_directory_of_that_name() {
    let project = modules();
    for (from, to) in [
        ("domain", "api"),
        ("com.x.domain", "api"),
        ("domain", "com.x.api"),
        ("domain/src/main/java/com/x/domain", "api"),
    ] {
        project
            .run(&["allows", from, to])
            .code(1)
            .stdout(contains("no: com.x.domain may not use com.x.api\n"));
    }
}

#[test]
fn a_directory_without_code_does_not_hide_the_package_of_its_name() {
    let project = Project::new(&[
        ("go.mod", "module example.com/shop\n\ngo 1.22\n"),
        ("internal/api/a.go", "package api\n"),
        ("internal/domain/d.go", "package domain\n"),
        ("api/service.proto", "syntax = \"proto3\";\n"),
    ]);
    forbid(&project, "internal/domain", "internal/api");
    for from in ["domain", "internal/domain"] {
        project
            .run(&["allows", from, "api"])
            .code(1)
            .stdout(contains("no: internal/domain may not use internal/api\n"));
    }
}

/// A C# project folder whose packages follow its name, with one file that does not.
fn shop(program: &str) -> Project {
    let project = Project::new(&[
        ("src/Acme.Shop/Program.cs", program),
        (
            "src/Acme.Shop/Domain/D.cs",
            "namespace Acme.Shop.Domain;\nclass D {}\n",
        ),
        (
            "src/Acme.Shop/Controllers/C.cs",
            "namespace Acme.Shop.Controllers;\nclass C {}\n",
        ),
        // Extension methods for a library usually take its namespace.
        (
            "src/Acme.Shop/ServiceCollectionExtensions.cs",
            "namespace Microsoft.Extensions.DependencyInjection;\nstatic class Extensions {}\n",
        ),
    ]);
    forbid(&project, "Acme.Shop.Infra**", "Acme.Shop.Controllers");
    project
}

#[test]
fn a_file_with_the_namespace_of_a_library_does_not_name_new_packages() {
    let in_the_namespace = "namespace Acme.Shop;\nclass Program {}\n";
    let top_level_statements = "System.Console.WriteLine(\"hello\");\n";
    for program in [in_the_namespace, top_level_statements] {
        let project = shop(program);
        for (new, name) in [
            ("src/Acme.Shop/Infra", "Acme.Shop.Infra"),
            ("src/Acme.Shop/Infra/Db.cs", "Acme.Shop.Infra"),
            ("src/Acme.Shop/Infra/Sql", "Acme.Shop.Infra.Sql"),
        ] {
            let message = format!(
                "package {name} is forbidden from depending on package Acme.Shop.Controllers"
            );
            project
                .run(&["allows", new, "Controllers"])
                .code(1)
                .stdout(contains(message));
        }
    }
}
