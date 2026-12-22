use super::harness::{case, file, Case, Expect};

#[path = "c_family_deps.rs"]
mod deps;
#[path = "c_family_limits.rs"]
mod limits;

const ROOTS: &[&str] = &["src"];

pub fn c_cases() -> Vec<Case> {
    cases(Family::c())
}

pub fn cpp_cases() -> Vec<Case> {
    cases(Family::cpp())
}

pub(super) struct Family {
    pub(super) language: &'static str,
    pub(super) source_ext: &'static str,
    pub(super) header_ext: &'static str,
    pub(super) cpp: bool,
}

impl Family {
    fn c() -> Self {
        Self {
            language: "c",
            source_ext: "c",
            header_ext: "h",
            cpp: false,
        }
    }

    fn cpp() -> Self {
        Self {
            language: "cpp",
            source_ext: "cpp",
            header_ext: "hpp",
            cpp: true,
        }
    }

    pub(super) fn src(&self, stem: &str) -> String {
        format!("{stem}.{}", self.source_ext)
    }

    pub(super) fn hdr(&self, stem: &str) -> String {
        format!("{stem}.{}", self.header_ext)
    }
}

fn cases(family: Family) -> Vec<Case> {
    let mut cases = Vec::new();
    cases.extend(contract_cases(&family));
    cases.extend(package_cases(&family));
    cases.extend(deps::dependency_cases(&family));
    cases.extend(limits::type_cases(&family));
    cases.extend(limits::limit_cases(&family));
    cases
}

fn contract_cases(family: &Family) -> Vec<Case> {
    if family.cpp {
        vec![
            fail(
                family,
                "min_interface_implementations",
                "unimplemented",
                "  min_interface_implementations:\n    min: 1\n",
                vec![file(
                    "src/api/store.hpp",
                    "class Store { public: virtual void save() = 0; };\n",
                )],
            ),
            pass(
                family,
                "min_interface_implementations",
                "implemented",
                "  min_interface_implementations:\n    min: 1\n",
                vec![
                    file(
                        "src/api/store.hpp",
                        "class Store { public: virtual void save() = 0; };\n",
                    ),
                    file(
                        "src/api/memory.cpp",
                        "#include \"store.hpp\"\nclass MemoryStore : public Store { public: void save() override {} };\n",
                    ),
                ],
            ),
            fail(
                family,
                "max_injected_dependencies",
                "wide-constructor",
                "  max_injected_dependencies: 2\n",
                vec![file(
                    "src/app/service.hpp",
                    "class Service { public: Service(Repo* a, Clock* b, Log* c) {} };\n",
                )],
            ),
            pass(
                family,
                "max_injected_dependencies",
                "narrow-constructor",
                "  max_injected_dependencies: 2\n",
                vec![file(
                    "src/app/service.hpp",
                    "class Service { public: Service(Repo* a, Clock* b, int c) {} };\n",
                )],
            ),
        ]
    } else {
        vec![
            skip(
                family,
                "min_interface_implementations",
                "not-applicable",
                "  min_interface_implementations:\n    min: 1\n",
                vec![file("src/api/store.h", "struct Store { int id; };\n")],
            ),
            skip(
                family,
                "max_injected_dependencies",
                "not-applicable",
                "  max_injected_dependencies: 2\n",
                vec![file(
                    "src/app/service.c",
                    "void service(int a, int b, int c) { (void)a; (void)b; (void)c; }\n",
                )],
            ),
        ]
    }
}

fn package_cases(family: &Family) -> Vec<Case> {
    vec![
        fail(
            family,
            "max_package_width",
            "three-modules",
            "  max_package_width: 2\n",
            module_files(family, "src/wide", &["a", "b", "c"]),
        ),
        pass(
            family,
            "max_package_width",
            "two-modules",
            "  max_package_width: 2\n",
            module_files(family, "src/wide", &["a", "b"]),
        ),
        fail(
            family,
            "max_package_depth",
            "deep-dir",
            "  max_package_depth: 2\n",
            vec![file(
                &family.src("src/a/b/c/leaf"),
                "int leaf(void) { return 1; }\n",
            )],
        ),
        pass(
            family,
            "max_package_depth",
            "shallow-dir",
            "  max_package_depth: 2\n",
            vec![file(
                &family.src("src/a/leaf"),
                "int leaf(void) { return 1; }\n",
            )],
        ),
    ]
}

pub(super) fn fail(
    family: &Family,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(
        family.language,
        rule,
        name,
        Expect::Finding,
        ROOTS,
        yaml,
        files,
    )
}

pub(super) fn pass(
    family: &Family,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    case(
        family.language,
        rule,
        name,
        Expect::Clean,
        ROOTS,
        yaml,
        files,
    )
}

fn skip(
    family: &Family,
    rule: &'static str,
    name: &'static str,
    yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    pass(family, rule, name, yaml, files)
}

fn module_files(family: &Family, dir: &str, names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| file(&family.src(&format!("{dir}/{name}")), "int n = 1;\n"))
        .collect()
}
