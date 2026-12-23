use super::{location_label, severity_label, subject_label, CheckReport, TextDetail};

pub(crate) fn render_text(report: &CheckReport, detail: TextDetail) -> String {
    let mut out = String::new();

    for note in &report.notes {
        out.push_str(&format!("note {note}\n"));
    }

    for finding in &report.findings {
        let location = location_label(finding.file.as_deref(), finding.line);
        let subject = subject_label(finding.package.as_deref(), finding.type_name.as_deref());
        match subject {
            Some(subject) => out.push_str(&format!(
                "{} {} {} {}: {}\n",
                severity_label(finding.severity),
                finding.rule_id,
                location,
                subject,
                finding.message
            )),
            None => out.push_str(&format!(
                "{} {} {} {}\n",
                severity_label(finding.severity),
                finding.rule_id,
                location,
                finding.message
            )),
        }
        for related in &finding.related {
            let location = location_label(Some(related.file.as_path()), related.line);
            out.push_str(&format!("  at {location} {}\n", related.message));
        }
    }

    for diagnostic in &report.diagnostics {
        let location = location_label(Some(diagnostic.file.as_path()), diagnostic.line);
        out.push_str(&format!(
            "warn parse_diagnostic {location} {}\n",
            diagnostic.message
        ));
    }

    match detail {
        TextDetail::Verbose => {
            push_unresolved(&mut out, report);
            push_excluded(&mut out, report);
        }
        TextDetail::Findings => {
            push_unresolved_count(&mut out, report);
            push_excluded_count(&mut out, report);
        }
    }

    out.push_str(&format!(
        "{} error(s), {} warning(s) in {} file(s){}\n",
        report.error_count(),
        report.warn_count(),
        report.files_checked,
        accepted_label(report)
    ));
    out
}

fn push_unresolved(out: &mut String, report: &CheckReport) {
    for unresolved in &report.unresolved {
        let location = location_label(Some(unresolved.from_file.as_path()), Some(unresolved.line));
        let kind = if unresolved.external {
            "external"
        } else {
            "unresolved"
        };
        let package = unresolved
            .from_package
            .as_ref()
            .map(|id| format!(" package {}", id.as_str()))
            .unwrap_or_default();
        out.push_str(&format!(
            "note unresolved_dependency {location}{package} {} ({kind})\n",
            unresolved.target
        ));
    }
}

/// An import that should resolve but does not is a dependency no rule can see,
/// so the count stays visible. External libraries are expected.
fn push_unresolved_count(out: &mut String, report: &CheckReport) {
    let count = report
        .unresolved
        .iter()
        .filter(|item| !item.external)
        .count();
    if count > 0 {
        out.push_str(&format!(
            "note {count} import(s) did not resolve and were not checked; list them with --verbose\n"
        ));
    }
}

fn push_excluded(out: &mut String, report: &CheckReport) {
    for file in &report.excluded {
        let location = location_label(Some(file.as_path()), None);
        out.push_str(&format!("note excluded_file {location}\n"));
    }
}

/// A list in the config is a choice. The built-in one is not, so the source
/// files that it hides stay visible.
fn push_excluded_count(out: &mut String, report: &CheckReport) {
    let count = report.excluded_by_default;
    if count > 0 {
        out.push_str(&format!(
            "note {count} source file(s) matched the default excludes and were not checked; list them with --verbose\n"
        ));
    }
}

fn accepted_label(report: &CheckReport) -> String {
    let mut label = String::new();
    for (count, name) in [
        (report.baselined, "in the baseline"),
        (report.suppressed, "suppressed"),
    ] {
        if count > 0 {
            label.push_str(&format!(", {count} {name}"));
        }
    }
    label
}
