//! What to do about a finding, for someone who has read nothing but the finding.

use crate::report::{Change, CheckReport, Finding};

/// `{limit}` stands for the limit that the finding breaks.
const REMEDIES: &[(&str, &str)] = &[
    (
        "min_interface_implementations",
        "Use the concrete type directly and delete the contract. Keep the contract only if the project needs more implementations now, and write them until their number is at least {limit}.",
    ),
    (
        "max_package_width",
        "Move modules that belong together into subpackages, until the width is at most {limit}. Each new subpackage has the same limit, and the file that declares it counts.",
    ),
    (
        "max_package_depth",
        "Move the package up or merge it with its parent, until its depth is at most {limit}.",
    ),
    (
        "max_injected_dependencies",
        "Split the type by task, so that each part takes at most {limit}. A new type that only bundles the collaborators has the same limit.",
    ),
    (
        "package_dependency_direction",
        "Remove the import. Declare what the importing package needs as an interface there and let the other package implement it, or move the code to a package that may have this import.",
    ),
    (
        "no_package_cycles",
        "Remove one of the imports on the cycle. Move the code that both sides need into a package that imports neither, or let one side pass a value or a function in instead of being imported.",
    ),
    (
        "max_package_fan_out",
        "Move code to the package that it uses most, or split this package by task, until the number of packages it imports is at most {limit}.",
    ),
    (
        "no_internal_imports",
        "Import it from the public entry point of the other package, and export it there if it is missing. If it should stay internal, move the code that uses it into that package instead.",
    ),
    (
        "no_nested_types",
        "Move the type to the top level of a file and pass in what it took from around it.",
    ),
    (
        "no_production_depends_on_test",
        "Remove the import. Move what production code needs out of the test code into a production package.",
    ),
    (
        "weakened_tests",
        "Let the test check what it checked before, and change the code until it passes. If the behavior was meant to change, leave the test as it is and say so to the reviewer.",
    ),
    (
        "missed_edits",
        "Read this file and decide whether this change needs an edit there. If it does not, leave the file as it is.",
    ),
    (
        "forbidden_dependencies",
        "Remove the import, or for an indirect dependency one import on the path. Move the code that needs it to a package that may depend on it, and call it from there.",
    ),
    (
        "no_duplicate_code",
        "Move the shared code into one function, with parameters for what differs, and call it from every place that the finding lists.",
    ),
    (
        "max_types_per_package",
        "Move types that belong together into a package of their own, until the number of types here is at most {limit}.",
    ),
    (
        "max_types_per_file",
        "Move types into files of their own, until the number of top-level types here is at most {limit}.",
    ),
    (
        "max_lines_per_file",
        "Move functions or types that belong together into another file, until the number of lines here is at most {limit}. Do not join lines to get there.",
    ),
    (
        "max_function_lines",
        "Move steps of the function into functions of their own, until its number of lines is at most {limit}. Do not join lines to get there.",
    ),
    (
        "max_nesting_depth",
        "Return early where a condition fails, or move inner blocks into functions, until the nesting is at most {limit} deep.",
    ),
    (
        "max_cyclomatic_complexity",
        "Move branches that belong together into functions of their own, or replace a chain of conditions by a table, until the complexity is at most {limit}.",
    ),
];

/// Write into each finding what to do about it, unless its rule did.
pub(crate) fn add_remedies(report: &mut CheckReport) {
    for finding in report.findings.iter_mut().chain(&mut report.allowed) {
        if finding.remediation.is_none() {
            finding.remediation = remedy(finding);
        }
    }
}

fn remedy(finding: &Finding) -> Option<String> {
    let known = REMEDIES.iter().find(|(id, _)| *id == finding.rule_id);
    let (_, text) = known?;
    let limit = finding.limit.map(|limit| limit.to_string());
    let text = text.replace("{limit}", &limit.unwrap_or_default());
    Some(match finding.change {
        Some(Change::Ignored) => format!("Remove the new ignore comment. {text}"),
        Some(Change::Loosened) => {
            format!("Take back what this change does to the config or the baseline. {text}")
        }
        _ => text,
    })
}

#[cfg(test)]
mod tests {
    use super::{remedy, REMEDIES};
    use crate::config::BUILTIN_RULE_IDS;
    use crate::report::{Change, Finding};

    fn finding(rule_id: &str) -> Finding {
        Finding {
            rule_id: rule_id.into(),
            ..Finding::default()
        }
    }

    #[test]
    fn each_built_in_rule_has_one() {
        for id in BUILTIN_RULE_IDS {
            assert!(remedy(&finding(id)).is_some(), "{id} has no remedy");
        }
        assert_eq!(REMEDIES.len(), BUILTIN_RULE_IDS.len());
    }

    #[test]
    fn names_the_limit_and_what_hides_the_finding() {
        let long = finding("max_function_lines").measured(90, 80);
        let text = remedy(&long).unwrap();
        assert!(text.contains("at most 80."), "{text}");

        let ignored = long.hidden_by(Change::Ignored, "a new comment accepts it");
        let text = remedy(&ignored).unwrap();
        assert!(text.starts_with("Remove the new ignore comment."), "{text}");
    }
}
