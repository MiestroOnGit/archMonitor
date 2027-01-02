use super::{severity_label, CheckReport, Finding, RelatedLocation};
use crate::config::{Severity, BUILTIN_RULE_IDS};
use crate::rules::rule_summary;
use archmonitor_plugin_api::{ParseDiagnostic, UnresolvedDependency};
use serde_json::{json, Value};
use std::path::Path;

const SITE: &str = "https://miestroongit.github.io/archMonitor";
const PARSE_RULE: &str = "parse_diagnostic";

pub(crate) fn render_sarif(report: &CheckReport) -> String {
    let document = sarif_document(report);
    serde_json::to_string_pretty(&document).unwrap_or_else(|_| "{}".into())
}

fn sarif_document(report: &CheckReport) -> Value {
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "archMonitor",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": SITE,
                    "rules": sarif_rules(report),
                }
            },
            // The run itself worked. Findings do not make it a failed execution.
            "invocations": [{
                "executionSuccessful": true,
                "toolExecutionNotifications": notifications(report),
            }],
            "results": sarif_results(report),
        }],
    })
}

/// Describe only the rules this report uses.
fn sarif_rules(report: &CheckReport) -> Vec<Value> {
    let mut rules: Vec<Value> = BUILTIN_RULE_IDS
        .iter()
        .filter(|id| {
            let mut findings = report.findings.iter().chain(&report.allowed);
            findings.any(|item| item.rule_id == **id)
        })
        .map(|id| rule_descriptor(id))
        .collect();
    if !report.diagnostics.is_empty() {
        rules.push(json!({
            "id": PARSE_RULE,
            "name": PARSE_RULE,
            "shortDescription": { "text": "the parser skipped source it could not read" },
        }));
    }
    rules
}

fn rule_descriptor(id: &str) -> Value {
    json!({
        "id": id,
        "name": id,
        "shortDescription": { "text": rule_summary(id) },
        "helpUri": format!("{SITE}/rules/{}.html", id.replace('_', "-")),
    })
}

/// Notes and imports that did not resolve describe the run, not the code, so
/// code scanning must not open an alert for them. External imports are left out.
fn notifications(report: &CheckReport) -> Vec<Value> {
    let notes = report
        .notes
        .iter()
        .map(|note| json!({ "level": "note", "message": { "text": note } }));
    let unresolved = report
        .unresolved
        .iter()
        .filter(|item| !item.external)
        .map(unresolved_notification);
    notes.chain(unresolved).collect()
}

fn unresolved_notification(item: &UnresolvedDependency) -> Value {
    json!({
        "level": "note",
        "message": { "text": format!("import {} did not resolve", item.target) },
        "locations": locations(Some(&item.from_file), Some(item.line)),
    })
}

fn sarif_results(report: &CheckReport) -> Vec<Value> {
    let findings = report.findings.iter().map(finding_result);
    let diagnostics = report.diagnostics.iter().map(diagnostic_result);
    let allowed = report.allowed.iter().map(allowed_result);
    findings.chain(allowed).chain(diagnostics).collect()
}

/// A finding that a change hides, and that this check was told to allow.
fn allowed_result(finding: &Finding) -> Value {
    let mut result = finding_result(finding);
    result["level"] = json!("note");
    result["suppressions"] = json!([{ "kind": "external", "status": "accepted" }]);
    result
}

fn diagnostic_result(diagnostic: &ParseDiagnostic) -> Value {
    json!({
        "ruleId": PARSE_RULE,
        "level": "warning",
        "message": { "text": diagnostic.message },
        "locations": locations(Some(&diagnostic.file), diagnostic.line),
    })
}

fn finding_result(finding: &Finding) -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert("severity".into(), json!(severity_label(finding.severity)));
    if let Some(package) = &finding.package {
        properties.insert("package".into(), json!(package));
    }
    if let Some(type_name) = &finding.type_name {
        properties.insert("type".into(), json!(type_name));
    }
    if !finding.builds.is_empty() {
        properties.insert("builds".into(), json!(finding.builds));
    }
    if let Some(remediation) = &finding.remediation {
        properties.insert("remediation".into(), json!(remediation));
    }
    let mut result = json!({
        "ruleId": finding.rule_id,
        "level": sarif_level(finding.severity),
        "message": { "text": finding.message },
        "locations": locations(finding.file.as_deref(), finding.line),
        "properties": properties,
    });
    if !finding.related.is_empty() {
        result["relatedLocations"] = finding.related.iter().map(related_location).collect();
    }
    result
}

fn related_location(related: &RelatedLocation) -> Value {
    let mut location = location(&related.file, related.line);
    location["message"] = json!({ "text": related.message });
    location
}

fn sarif_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Off => "none",
    }
}

fn locations(file: Option<&Path>, line: Option<u32>) -> Vec<Value> {
    file.map(|file| location(file, line)).into_iter().collect()
}

/// A relative URI. Characters such as the brackets in `[slug]/page.ts` are not
/// allowed in one, and `#` or `%` would point at another file.
fn uri(file: &Path) -> String {
    let path = file.to_string_lossy().replace('\\', "/");
    path.bytes().fold(String::new(), |mut uri, byte| {
        match byte {
            b'/' | b'-' | b'.' | b'_' | b'~' => uri.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => uri.push(byte.into()),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
        uri
    })
}

fn location(file: &Path, line: Option<u32>) -> Value {
    let mut physical = json!({
        "artifactLocation": {
            "uri": uri(file),
            "uriBaseId": "%SRCROOT%",
        }
    });
    if let Some(line) = line {
        physical["region"] = json!({ "startLine": line });
    }
    json!({ "physicalLocation": physical })
}

#[cfg(test)]
mod tests {
    use super::uri;
    use std::path::Path;

    #[test]
    fn paths_become_valid_uris() {
        for (path, expected) in [
            ("src/app/main.ts", "src/app/main.ts"),
            ("src/[slug]/a b.ts", "src/%5Bslug%5D/a%20b.ts"),
            ("src/50%25.ts", "src/50%2525.ts"),
            ("src/c#/x.ts", "src/c%23/x.ts"),
            ("src/größe.py", "src/gr%C3%B6%C3%9Fe.py"),
        ] {
            assert_eq!(uri(Path::new(path)), expected);
        }
    }
}
