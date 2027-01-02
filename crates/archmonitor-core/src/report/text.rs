use super::{location_label, severity_label, subject_label, CheckReport, Finding, TextDetail};

pub(crate) fn render_text(report: &CheckReport, detail: TextDetail) -> String {
    let mut out = String::new();

    for note in &report.notes {
        out.push_str(&format!("note {note}\n"));
    }

    for finding in &report.findings {
        push_finding(&mut out, severity_label(finding.severity), finding);
    }
    for finding in &report.allowed {
        push_finding(&mut out, "allowed", finding);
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

    if report.manifests_checked != 0 {
        out.push_str(&format!(
            "{} build manifest(s) checked\n",
            report.manifests_checked
        ));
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

fn push_finding(out: &mut String, label: &str, finding: &Finding) {
    let location = location_label(finding.file.as_deref(), finding.line);
    let subject = subject_label(finding.package.as_deref(), finding.type_name.as_deref());
    let subject = subject.map(|subject| format!("{subject}: "));
    out.push_str(&format!(
        "{label} {} {location} {}{}\n",
        finding.rule_id,
        subject.unwrap_or_default(),
        finding.message
    ));
    if !finding.builds.is_empty() {
        out.push_str(&format!("  build {}\n", finding.builds.join(" or ")));
    }
    for related in &finding.related {
        let location = location_label(Some(related.file.as_path()), related.line);
        out.push_str(&format!("  at {location} {}\n", related.message));
    }
    if let Some(remediation) = &finding.remediation {
        out.push_str(&format!("  fix: {remediation}\n"));
    }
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
    let excluded = &report.excluded;
    for (kind, paths) in [
        ("excluded_directory", &excluded.directories),
        ("excluded_file", &excluded.files),
    ] {
        for path in paths {
            let location = location_label(Some(path.as_path()), None);
            out.push_str(&format!("note {kind} {location}\n"));
        }
    }
}

/// A list in the config is a choice. The built-in one is not, so what it hides
/// stays visible. The source files in a directory are not counted, because the
/// check does not read an excluded directory.
fn push_excluded_count(out: &mut String, report: &CheckReport) {
    let directories = match report.excluded.default_directories {
        0 => None,
        1 => Some("1 directory".to_string()),
        count => Some(format!("{count} directories")),
    };
    let files = match report.excluded.default_files {
        0 => None,
        count => Some(format!("{count} source file(s)")),
    };
    let parts: Vec<String> = directories.into_iter().chain(files).collect();
    if !parts.is_empty() {
        out.push_str(&format!(
            "note the default excludes left out {}; list them with --verbose\n",
            parts.join(" and ")
        ));
    }
}

fn accepted_label(report: &CheckReport) -> String {
    let mut label = String::new();
    for (count, name) in [
        (report.baselined, "in the baseline"),
        (report.suppressed, "suppressed"),
        (report.known, "from before this change"),
        (report.allowed.len(), "allowed"),
    ] {
        if count > 0 {
            label.push_str(&format!(", {count} {name}"));
        }
    }
    label
}
