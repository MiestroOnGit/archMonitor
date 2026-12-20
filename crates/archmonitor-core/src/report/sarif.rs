use super::{severity_label, CheckReport};
use crate::config::Severity;
use serde_json::{json, Value};
use std::collections::BTreeSet;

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
                    "informationUri": "https://example.invalid/archMonitor",
                    "rules": sarif_rules(report),
                }
            },
            "invocations": [{
                "executionSuccessful": report.error_count() == 0,
                "toolExecutionNotifications": sarif_notes(report),
            }],
            "results": sarif_results(report),
        }],
    })
}

fn sarif_rules(report: &CheckReport) -> Vec<Value> {
    sarif_rule_ids(report)
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "name": id,
                "shortDescription": { "text": id },
            })
        })
        .collect()
}

fn sarif_rule_ids(report: &CheckReport) -> BTreeSet<String> {
    let mut rule_ids = BTreeSet::new();
    for finding in &report.findings {
        rule_ids.insert(finding.rule_id.clone());
    }
    if !report.diagnostics.is_empty() {
        rule_ids.insert("parse_diagnostic".into());
    }
    if !report.unresolved.is_empty() {
        rule_ids.insert("unresolved_dependency".into());
    }
    rule_ids
}

fn sarif_notes(report: &CheckReport) -> Vec<Value> {
    report
        .notes
        .iter()
        .map(|note| {
            json!({
                "level": "note",
                "message": { "text": note },
            })
        })
        .collect()
}

fn sarif_results(report: &CheckReport) -> Vec<Value> {
    let mut results = Vec::new();
    for finding in &report.findings {
        results.push(finding_result(finding));
    }
    for diagnostic in &report.diagnostics {
        results.push(diagnostic_result(diagnostic));
    }
    for unresolved in &report.unresolved {
        results.push(unresolved_result(unresolved));
    }
    results
}

fn diagnostic_result(diagnostic: &archmonitor_plugin_api::ParseDiagnostic) -> Value {
    json!({
        "ruleId": "parse_diagnostic",
        "level": "warning",
        "message": { "text": diagnostic.message },
        "locations": [physical_location(Some(&diagnostic.file), diagnostic.line)],
    })
}

fn unresolved_result(unresolved: &archmonitor_plugin_api::UnresolvedDependency) -> Value {
    let kind = if unresolved.external {
        "external"
    } else {
        "unresolved"
    };
    let mut properties = json!({
        "target": unresolved.target,
        "kind": kind,
    });
    if let Some(package) = &unresolved.from_package {
        properties["package"] = json!(package.as_str());
    }
    json!({
        "ruleId": "unresolved_dependency",
        "level": "note",
        "message": { "text": format!("{} ({kind})", unresolved.target) },
        "locations": [physical_location(Some(&unresolved.from_file), Some(unresolved.line))],
        "properties": properties,
    })
}

fn finding_result(finding: &super::Finding) -> Value {
    let mut result = json!({
        "ruleId": finding.rule_id,
        "level": sarif_level(finding.severity),
        "message": { "text": finding.message },
        "locations": [physical_location(finding.file.as_ref(), finding.line)],
    });

    let mut properties = serde_json::Map::new();
    properties.insert("severity".into(), json!(severity_label(finding.severity)));
    if let Some(package) = &finding.package {
        properties.insert("package".into(), json!(package));
    }
    if let Some(type_name) = &finding.type_name {
        properties.insert("type".into(), json!(type_name));
    }
    result["properties"] = Value::Object(properties);
    result
}

fn sarif_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Off => "none",
    }
}

fn physical_location(file: Option<&std::path::PathBuf>, line: Option<u32>) -> Value {
    let mut physical = serde_json::Map::new();
    if let Some(file) = file {
        physical.insert(
            "artifactLocation".into(),
            json!({ "uri": file.to_string_lossy().replace('\\', "/") }),
        );
    }
    if let Some(line) = line {
        physical.insert("region".into(), json!({ "startLine": line }));
    }
    json!({ "physicalLocation": Value::Object(physical) })
}
