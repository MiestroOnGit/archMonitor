use super::super::harness::{file, Case};
use super::{fail, pass, Family};

pub fn dependency_cases(family: &Family) -> Vec<Case> {
    let mut cases = graph_dependency_cases(family);
    cases.extend(boundary_dependency_cases(family));
    cases
}

fn graph_dependency_cases(family: &Family) -> Vec<Case> {
    vec![
        fail(
            family,
            "package_dependency_direction",
            "upward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file(&family.hdr("src/api/api"), "int api(void);\n"),
                file(
                    &family.src("src/domain/domain"),
                    format!(
                        "#include \"../api/api.{}\"\nint domain(void) {{ return 1; }}\n",
                        family.header_ext
                    ),
                ),
            ],
        ),
        pass(
            family,
            "package_dependency_direction",
            "downward",
            "  package_dependency_direction:\n    layers: [api, domain]\n",
            vec![
                file(
                    &family.src("src/api/api"),
                    format!(
                        "#include \"../domain/domain.{}\"\nint api(void) {{ return 1; }}\n",
                        family.header_ext
                    ),
                ),
                file(&family.hdr("src/domain/domain"), "int domain(void);\n"),
            ],
        ),
        fail(
            family,
            "no_package_cycles",
            "two-cycle",
            "  no_package_cycles: true\n",
            cycle_files(family, true),
        ),
        pass(
            family,
            "no_package_cycles",
            "one-way",
            "  no_package_cycles: true\n",
            cycle_files(family, false),
        ),
        fail(
            family,
            "max_package_fan_out",
            "three-targets",
            "  max_package_fan_out: 2\n",
            fan_files(family, 3),
        ),
        pass(
            family,
            "max_package_fan_out",
            "two-targets",
            "  max_package_fan_out: 2\n",
            fan_files(family, 2),
        ),
    ]
}

fn boundary_dependency_cases(family: &Family) -> Vec<Case> {
    vec![
        fail(
            family,
            "no_internal_imports",
            "non-header",
            "  no_internal_imports: true\n",
            internal_files(family, true),
        ),
        pass(
            family,
            "no_internal_imports",
            "package-header",
            "  no_internal_imports: true\n",
            internal_files(family, false),
        ),
        fail(
            family,
            "no_production_depends_on_test",
            "src-includes-tests",
            "  no_production_depends_on_test: true\n",
            prod_test_files(family, true),
        ),
        pass(
            family,
            "no_production_depends_on_test",
            "src-only",
            "  no_production_depends_on_test: true\n",
            prod_test_files(family, false),
        ),
        fail(
            family,
            "forbidden_dependencies",
            "domain-to-infra",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(family, true),
        ),
        pass(
            family,
            "forbidden_dependencies",
            "domain-only",
            "  forbidden_dependencies:\n    forbidden:\n      - from: domain\n        to: infrastructure\n",
            forbidden_files(family, false),
        ),
    ]
}

fn cycle_files(family: &Family, cycle: bool) -> Vec<(String, String)> {
    let back = if cycle {
        format!("#include \"../a/a.{}\"\n", family.header_ext)
    } else {
        String::new()
    };
    vec![
        file(&family.hdr("src/a/a"), "int a(void);\n"),
        file(
            &family.src("src/a/a"),
            format!(
                "#include \"../b/b.{}\"\nint a(void) {{ return 1; }}\n",
                family.header_ext
            ),
        ),
        file(&family.hdr("src/b/b"), "int b(void);\n"),
        file(
            &family.src("src/b/b"),
            format!("{back}int b(void) {{ return 1; }}\n"),
        ),
    ]
}

fn fan_files(family: &Family, count: usize) -> Vec<(String, String)> {
    let includes: String = (0..count)
        .map(|index| format!("#include \"../p{index}/p{index}.{}\"\n", family.header_ext))
        .collect();
    let mut files = vec![file(
        &family.src("src/app/app"),
        format!("{includes}int app(void) {{ return 1; }}\n"),
    )];
    for index in 0..count {
        files.push(file(
            &family.hdr(&format!("src/p{index}/p{index}")),
            "int n(void);\n",
        ));
    }
    files
}

fn internal_files(family: &Family, internal: bool) -> Vec<(String, String)> {
    let include = if internal {
        format!("#include \"../lib/impl.{}\"\n", family.source_ext)
    } else {
        format!("#include \"../lib/api.{}\"\n", family.header_ext)
    };
    vec![
        file(&family.hdr("src/lib/api"), "int api(void);\n"),
        file(
            &family.src("src/lib/impl"),
            "int impl_fn(void) { return 1; }\n",
        ),
        file(
            &family.src("src/app/main"),
            format!("{include}int main(void) {{ return 0; }}\n"),
        ),
    ]
}

fn prod_test_files(family: &Family, depends: bool) -> Vec<(String, String)> {
    let include = if depends {
        format!("#include \"../tests/helper.{}\"\n", family.header_ext)
    } else {
        String::new()
    };
    vec![
        file(
            &family.src("src/app/main"),
            format!("{include}int main(void) {{ return 0; }}\n"),
        ),
        file(&family.hdr("src/tests/helper"), "int helper(void);\n"),
        file(
            &family.src("src/app/peer"),
            "int peer(void) { return 1; }\n",
        ),
    ]
}

fn forbidden_files(family: &Family, depends: bool) -> Vec<(String, String)> {
    let include = if depends {
        format!(
            "#include \"../infrastructure/store.{}\"\n",
            family.header_ext
        )
    } else {
        String::new()
    };
    vec![
        file(
            &family.src("src/domain/domain"),
            format!("{include}int domain(void) {{ return 1; }}\n"),
        ),
        file(
            &family.hdr("src/infrastructure/store"),
            "int store(void);\n",
        ),
    ]
}
