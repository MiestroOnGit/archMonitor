use super::harness::{case, file, Case, Expect};

#[path = "ecma_deps.rs"]
mod deps;
#[path = "ecma_limits.rs"]
mod limits;

const ROOTS: &[&str] = &["src"];

pub fn typescript_cases() -> Vec<Case> {
    cases(Dialect::typescript())
}

pub fn javascript_cases() -> Vec<Case> {
    cases(Dialect::javascript())
}

pub(super) struct Dialect {
    pub(super) language: &'static str,
    pub(super) ext: &'static str,
    pub(super) index: &'static str,
    pub(super) typed: bool,
}

impl Dialect {
    fn typescript() -> Self {
        Self {
            language: "typescript",
            ext: "ts",
            index: "index.ts",
            typed: true,
        }
    }

    fn javascript() -> Self {
        Self {
            language: "javascript",
            ext: "js",
            index: "index.js",
            typed: false,
        }
    }

    pub(super) fn path(&self, stem: &str) -> String {
        format!("{stem}.{}", self.ext)
    }
}

fn cases(dialect: Dialect) -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(contract_cases(&dialect));
    cases.extend(package_cases(&dialect));
    cases.extend(deps::dependency_cases(&dialect));
    cases.extend(limits::type_cases(&dialect));
    cases.extend(limits::limit_cases(&dialect));
    cases
}

fn contract_cases(dialect: &Dialect) -> Vec<Case> {
    let mut cases = vec![
        fail(
            dialect,
            "max_injected_dependencies",
            "wide-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                &dialect.path("src/app/service"),
                ctor_source(dialect, 3),
            )],
        ),
        pass(
            dialect,
            "max_injected_dependencies",
            "narrow-constructor",
            "  max_injected_dependencies: 2\n",
            vec![file(
                &dialect.path("src/app/service"),
                ctor_source(dialect, 2),
            )],
        ),
    ];
    if dialect.typed {
        cases.push(fail(
            dialect,
            "min_interface_implementations",
            "unimplemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![file(
                "src/api/port.ts",
                "export interface Port { run(): void }\n",
            )],
        ));
        cases.push(pass(
            dialect,
            "min_interface_implementations",
            "implemented",
            "  min_interface_implementations:\n    min: 1\n",
            vec![
                file("src/api/port.ts", "export interface Port { run(): void }\n"),
                file(
                    "src/api/impl.ts",
                    "import { Port } from './port';\nexport class Impl implements Port { run() {} }\n",
                ),
            ],
        ));
    } else {
        cases.push(skip(
            dialect,
            "min_interface_implementations",
            "not-applicable",
            "  min_interface_implementations:\n    min: 1\n",
            vec![file("src/api/port.js", "export class Port { run() {} }\n")],
        ));
    }
    cases
}

fn package_cases(dialect: &Dialect) -> Vec<Case> {
    vec![
        fail(
            dialect,
            "max_package_width",
            "three-modules",
            "  max_package_width: 2\n",
            module_files(dialect, "src/wide", &["a", "b", "c"]),
        ),
        pass(
            dialect,
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            module_files(dialect, "src/wide", &["a", "b"]),
        ),
        fail(
            dialect,
            "max_package_depth",
            "deep-dir",
            "  max_package_depth: 2\n",
            vec![file(
                &dialect.path("src/a/b/c/leaf"),
                "export const leaf = 1;\n",
            )],
        ),
        pass(
            dialect,
            "max_package_depth",
            "shallow-dir",
            "  max_package_depth: 2\n",
            vec![file(
                &dialect.path("src/a/leaf"),
                "export const leaf = 1;\n",
            )],
        ),
    ]
}

pub(super) fn fail(
    dialect: &Dialect,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(
        dialect.language,
        rule,
        name,
        Expect::Finding,
        ROOTS,
        yaml,
        files,
    )
}

pub(super) fn pass(
    dialect: &Dialect,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(
        dialect.language,
        rule,
        name,
        Expect::Clean,
        ROOTS,
        yaml,
        files,
    )
}

fn skip(
    dialect: &Dialect,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    pass(dialect, rule, name, yaml, files)
}

fn ctor_source(dialect: &Dialect, count: usize) -> String {
    let params: Vec<String> = (0..count)
        .map(|index| {
            if dialect.typed {
                format!("d{index}: D{index}")
            } else {
                format!("d{index}")
            }
        })
        .collect();
    let classes: String = (0..count)
        .map(|index| format!("class D{index} {{}}\n"))
        .collect();
    format!(
        "export class Service {{\n  constructor({}) {{}}\n}}\n{classes}",
        params.join(", ")
    )
}

fn module_files(dialect: &Dialect, dir: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| {
            file(
                &dialect.path(&format!("{dir}/{name}")),
                "export const n = 1;\n",
            )
        })
        .collect()
}
