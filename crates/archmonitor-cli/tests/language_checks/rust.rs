use super::harness::{case, file, Case, Expect};

#[path = "rust_limits.rs"]
mod limits;

const LANG: &str = "rust";
const ROOTS: &[&str] = &["src"];

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(contract_cases());
    cases.extend(package_cases());
    cases.extend(dependency_cases());
    cases.extend(type_cases());
    cases.extend(limits::limit_cases());
    cases
}

fn contract_cases() -> Vec<Case> {
    vec![
        fail(
            "min_interface_implementations",
            "unimplemented",
            "  min_interface_implementations:\n    min: 1\n",
            crate_files(&[("src/lib.rs", "pub trait Port { fn run(&self); }\n")]),
        ),
        pass(
            "min_interface_implementations",
            "implemented",
            "  min_interface_implementations:\n    min: 1\n",
            crate_files(&[(
                "src/lib.rs",
                "pub trait Port { fn run(&self); }\npub struct Impl;\nimpl Port for Impl { fn run(&self) {} }\n",
            )]),
        ),
        fail(
            "max_injected_dependencies",
            "wide-new",
            "  max_injected_dependencies: 2\n",
            crate_files(&[(
                "src/lib.rs",
                "pub struct Service;\nimpl Service { pub fn new(a: A, b: B, c: C) -> Self { let _ = (a, b, c); Self } }\npub struct A;\npub struct B;\npub struct C;\n",
            )]),
        ),
        pass(
            "max_injected_dependencies",
            "narrow-new",
            "  max_injected_dependencies: 2\n",
            crate_files(&[(
                "src/lib.rs",
                "pub struct Service;\nimpl Service { pub fn new(a: A, b: B) -> Self { let _ = (a, b); Self } }\npub struct A;\npub struct B;\n",
            )]),
        ),
    ]
}

fn package_cases() -> Vec<Case> {
    vec![
        fail(
            "max_package_width",
            "three-modules",
            "  max_package_width: 2\n",
            crate_files(&[
                ("src/lib.rs", "mod a;\nmod b;\nmod c;\n"),
                ("src/a.rs", "pub fn a() {}\n"),
                ("src/b.rs", "pub fn b() {}\n"),
                ("src/c.rs", "pub fn c() {}\n"),
            ]),
        ),
        pass(
            "max_package_width",
            "one-module",
            "  max_package_width: 2\n",
            crate_files(&[("src/lib.rs", "mod a;\n"), ("src/a.rs", "pub fn a() {}\n")]),
        ),
        fail(
            "max_package_depth",
            "deep-modules",
            "  max_package_depth: 2\n",
            crate_files(&[
                ("src/lib.rs", "mod a;\n"),
                ("src/a.rs", "mod b;\n"),
                ("src/a/b.rs", "mod c;\n"),
                ("src/a/b/c.rs", "pub fn c() {}\n"),
            ]),
        ),
        pass(
            "max_package_depth",
            "shallow-modules",
            "  max_package_depth: 2\n",
            crate_files(&[("src/lib.rs", "mod a;\n"), ("src/a.rs", "pub fn a() {}\n")]),
        ),
    ]
}

fn dependency_cases() -> Vec<Case> {
    let mut cases = graph_dependency_cases();
    cases.extend(boundary_dependency_cases());
    cases.extend(mod_declaration_cases());
    cases
}

fn graph_dependency_cases() -> Vec<Case> {
    vec![
        fail(
            "package_dependency_direction",
            "upward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            crate_files(&[
                ("src/lib.rs", "mod api;\nmod domain;\n"),
                ("src/api.rs", "pub struct Api;\n"),
                (
                    "src/domain.rs",
                    "use crate::api::Api;\npub struct Domain(pub Api);\n",
                ),
            ]),
        ),
        pass(
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            crate_files(&[
                ("src/lib.rs", "mod api;\nmod domain;\n"),
                (
                    "src/api.rs",
                    "use crate::domain::Domain;\npub struct Api(pub Domain);\n",
                ),
                ("src/domain.rs", "pub struct Domain;\n"),
            ]),
        ),
        fail(
            "no_package_cycles",
            "two-cycle",
            "  no_package_cycles: true\n",
            cycle_files(true),
        ),
        pass(
            "no_package_cycles",
            "one-way",
            "  no_package_cycles: true\n",
            cycle_files(false),
        ),
        fail(
            "max_package_fan_out",
            "three-targets",
            "  max_package_fan_out: 2\n",
            fan_files(3),
        ),
        pass(
            "max_package_fan_out",
            "two-targets",
            "  max_package_fan_out: 2\n",
            fan_files(2),
        ),
    ]
}

/// A `mod` item declares a module and is not a use of it.
fn mod_declaration_cases() -> Vec<Case> {
    vec![pass(
        "no_internal_imports",
        "declared-internal-module",
        "  no_internal_imports: true\n",
        crate_files(&[
            ("src/lib.rs", "mod api;\nmod app;\n"),
            ("src/api/mod.rs", "mod internal;\npub struct Api;\n"),
            ("src/api/internal.rs", "pub struct Secret;\n"),
            (
                "src/app.rs",
                "use crate::api::Api;\npub struct App(pub Api);\n",
            ),
        ]),
    )]
}

fn boundary_dependency_cases() -> Vec<Case> {
    vec![
        fail(
            "no_internal_imports",
            "internal-module",
            "  no_internal_imports: true\n",
            crate_files(&[
                ("src/lib.rs", "mod app;\nmod internal;\n"),
                (
                    "src/app.rs",
                    "use crate::internal::Secret;\npub struct App(pub Secret);\n",
                ),
                ("src/internal.rs", "pub struct Secret;\n"),
            ]),
        ),
        pass(
            "no_internal_imports",
            "lib-entry",
            "  no_internal_imports: true\n",
            crate_files(&[
                ("src/lib.rs", "mod app;\npub struct Api;\n"),
                (
                    "src/app.rs",
                    "use crate::Api;\npub struct App(pub Api);\n",
                ),
            ]),
        ),
        fail(
            "no_production_depends_on_test",
            "lib-uses-test-mod",
            "  no_production_depends_on_test: true\n",
            crate_files(&[
                (
                    "src/lib.rs",
                    "mod helper_test;\nuse helper_test::Helper;\npub struct App(pub Helper);\n",
                ),
                ("src/helper_test.rs", "pub struct Helper;\n"),
            ]),
        ),
        pass(
            "no_production_depends_on_test",
            "lib-uses-prod-mod",
            "  no_production_depends_on_test: true\n",
            crate_files(&[
                (
                    "src/lib.rs",
                    "mod helper;\nuse helper::Helper;\npub struct App(pub Helper);\n",
                ),
                ("src/helper.rs", "pub struct Helper;\n"),
            ]),
        ),
        fail(
            "forbidden_dependencies",
            "domain-to-infra",
            "  forbidden_dependencies:\n    forbidden:\n      - from: demo::domain\n        to: demo::infrastructure\n",
            forbidden_files(true),
        ),
        pass(
            "forbidden_dependencies",
            "domain-only",
            "  forbidden_dependencies:\n    forbidden:\n      - from: demo::domain\n        to: demo::infrastructure\n",
            forbidden_files(false),
        ),
    ]
}

fn type_cases() -> Vec<Case> {
    vec![
        fail(
            "no_nested_types",
            "fn-local-type",
            "  no_nested_types: true\n",
            crate_files(&[(
                "src/lib.rs",
                "pub fn build() { struct Local; let _ = Local; }\n",
            )]),
        ),
        pass(
            "no_nested_types",
            "top-level",
            "  no_nested_types: true\n",
            crate_files(&[("src/lib.rs", "pub struct Outer;\n")]),
        ),
        fail(
            "max_types_per_package",
            "three-types",
            "  max_types_per_package: 2\n",
            crate_files(&[(
                "src/lib.rs",
                "pub struct A;\npub struct B;\npub struct C;\n",
            )]),
        ),
        pass(
            "max_types_per_package",
            "two-types",
            "  max_types_per_package: 2\n",
            crate_files(&[("src/lib.rs", "pub struct A;\npub struct B;\n")]),
        ),
        fail(
            "max_types_per_file",
            "three-types",
            "  max_types_per_file: 2\n",
            crate_files(&[(
                "src/lib.rs",
                "pub struct A;\npub struct B;\npub struct C;\n",
            )]),
        ),
        pass(
            "max_types_per_file",
            "two-types",
            "  max_types_per_file: 2\n",
            crate_files(&[("src/lib.rs", "pub struct A;\npub struct B;\n")]),
        ),
    ]
}

pub(super) fn fail(
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(LANG, rule, name, Expect::Finding, ROOTS, yaml, files)
}

pub(super) fn pass(
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(LANG, rule, name, Expect::Clean, ROOTS, yaml, files)
}

pub(super) fn crate_files(files: &[(&str, &str)]) -> Vec<(String, String)> {
    crate_files_owned(
        files
            .iter()
            .map(|(path, contents)| ((*path).to_string(), (*contents).to_string()))
            .collect(),
    )
}

pub(super) fn crate_lib(contents: impl Into<String>) -> Vec<(String, String)> {
    crate_files_owned(vec![file("src/lib.rs", contents)])
}

fn cycle_files(cycle: bool) -> Vec<(String, String)> {
    let back = if cycle {
        "use crate::cycle_a::CycleA;\npub struct CycleB(pub Option<Box<CycleA>>);\n"
    } else {
        "pub struct CycleB;\n"
    };
    crate_files(&[
        ("src/lib.rs", "mod cycle_a;\nmod cycle_b;\n"),
        (
            "src/cycle_a.rs",
            "use crate::cycle_b::CycleB;\npub struct CycleA(pub Option<Box<CycleB>>);\n",
        ),
        ("src/cycle_b.rs", back),
    ])
}

fn fan_files(count: usize) -> Vec<(String, String)> {
    let mods: String = (0..count)
        .map(|index| format!("pub mod p{index};\n"))
        .collect();
    let uses: String = (0..count)
        .map(|index| format!("use crate::hub::p{index}::T{index};\n"))
        .collect();
    let mut owned = vec![
        ("src/lib.rs".to_string(), "mod hub;\nmod app;\n".to_string()),
        ("src/hub.rs".to_string(), mods),
        ("src/app.rs".to_string(), format!("{uses}pub struct App;\n")),
    ];
    for index in 0..count {
        owned.push((
            format!("src/hub/p{index}.rs"),
            format!("pub struct T{index};\n"),
        ));
    }
    crate_files_owned(owned)
}

fn crate_files_owned(files: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out = vec![file(
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )];
    out.extend(files);
    out
}

fn forbidden_files(depends: bool) -> Vec<(String, String)> {
    let body = if depends {
        "use crate::infrastructure::Store;\npub struct Domain(pub Store);\n"
    } else {
        "pub struct Domain;\n"
    };
    crate_files(&[
        ("src/lib.rs", "mod domain;\nmod infrastructure;\n"),
        ("src/domain.rs", body),
        ("src/infrastructure.rs", "pub struct Store;\n"),
    ])
}
