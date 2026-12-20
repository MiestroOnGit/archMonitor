use super::{location_label, severity_label, subject_label, CheckReport};

pub(crate) fn render_text(report: &CheckReport) -> String {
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
    }

    for diagnostic in &report.diagnostics {
        let location = location_label(Some(diagnostic.file.as_path()), diagnostic.line);
        out.push_str(&format!(
            "warn parse_diagnostic {location} {}\n",
            diagnostic.message
        ));
    }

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

    out.push_str(&format!(
        "{} error(s), {} warning(s)\n",
        report.error_count(),
        report.warn_count()
    ));
    out
}
