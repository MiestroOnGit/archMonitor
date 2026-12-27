use archmonitor_core::{render_report, CheckReport, Finding, OutputFormat, Severity, TextDetail};
use std::path::PathBuf;

fn sample_report() -> CheckReport {
    let json = r#"{
        "findings": [{
            "rule_id": "max_package_width",
            "severity": "error",
            "message": "package width 9 exceeds 8",
            "file": "backend/src/Wide.java",
            "line": 12,
            "package": "com.example.wide",
            "type_name": "Wide"
        }],
        "diagnostics": [{
            "file": "backend/src/Broken.java",
            "line": 3,
            "message": "unexpected token"
        }],
        "unresolved": [{
            "from_package": "typescript:frontend/src",
            "from_file": "frontend/src/api.ts",
            "line": 1,
            "target": "$lib/api",
            "external": true
        }],
        "notes": ["ignored TOML config archmonitor.toml because YAML is present"]
    }"#;
    serde_json::from_str(json).expect("sample report")
}

#[test]
fn text_report_includes_rule_location_and_subject() {
    let rendered = render_report(&sample_report(), OutputFormat::Text, TextDetail::Findings);
    assert!(rendered.contains("error max_package_width backend/src/Wide.java:12"));
    assert!(rendered.contains("package com.example.wide type Wide"));
    assert!(rendered.contains("package width 9 exceeds 8"));
    assert!(rendered.contains("parse_diagnostic backend/src/Broken.java:3"));
    assert!(rendered.contains("1 error(s), 1 warning(s) in 0 file(s)"));
}

#[test]
fn text_report_lists_imports_only_when_verbose() {
    let mut report = sample_report();
    let mut local = report.unresolved[0].clone();
    local.target = "./missing".into();
    local.external = false;
    report.unresolved.push(local);

    let short = render_report(&report, OutputFormat::Text, TextDetail::Findings);
    assert!(!short.contains("$lib/api"), "{short}");
    assert!(
        short.contains("note 1 import(s) did not resolve"),
        "{short}"
    );

    let verbose = render_report(&report, OutputFormat::Text, TextDetail::Verbose);
    assert!(verbose.contains("unresolved_dependency frontend/src/api.ts:1"));
    assert!(verbose.contains("$lib/api (external)"), "{verbose}");
    assert!(verbose.contains("./missing (unresolved)"), "{verbose}");
}

#[test]
fn sarif_report_keeps_run_details_out_of_the_results() {
    let mut report = sample_report();
    let mut local = report.unresolved[0].clone();
    local.target = "./missing".into();
    local.external = false;
    report.unresolved.push(local);

    let rendered = render_report(&report, OutputFormat::Sarif, TextDetail::Findings);
    let value: serde_json::Value = serde_json::from_str(&rendered).expect("sarif");
    let run = &value["runs"][0];
    let results = run["results"].as_array().unwrap();
    let rule_ids: Vec<_> = results.iter().map(|item| &item["ruleId"]).collect();
    assert_eq!(rule_ids, ["max_package_width", "parse_diagnostic"]);

    let invocation = &run["invocations"][0];
    assert_eq!(invocation["executionSuccessful"], true);
    let notes = invocation["toolExecutionNotifications"].to_string();
    assert!(notes.contains("./missing"), "{notes}");
    assert!(!notes.contains("$lib/api"), "{notes}");

    let driver = &run["tool"]["driver"];
    assert_eq!(driver["version"], env!("CARGO_PKG_VERSION"));
    let rule = &driver["rules"][0];
    assert_ne!(rule["shortDescription"]["text"], "max_package_width");
    assert!(rule["helpUri"]
        .as_str()
        .unwrap()
        .ends_with("/rules/max-package-width.html"));
}

#[test]
fn json_report_includes_findings_diagnostics_and_unresolved() {
    let rendered = render_report(&sample_report(), OutputFormat::Json, TextDetail::Findings);
    let value: serde_json::Value = serde_json::from_str(&rendered).expect("json");
    assert_eq!(value["findings"][0]["rule_id"], "max_package_width");
    assert_eq!(value["findings"][0]["package"], "com.example.wide");
    assert_eq!(value["findings"][0]["type_name"], "Wide");
    assert_eq!(value["findings"][0]["line"], 12);
    assert_eq!(value["diagnostics"][0]["message"], "unexpected token");
    assert_eq!(value["unresolved"][0]["target"], "$lib/api");
}

#[test]
fn sarif_report_includes_rule_location_and_subject() {
    let rendered = render_report(&sample_report(), OutputFormat::Sarif, TextDetail::Findings);
    let value: serde_json::Value = serde_json::from_str(&rendered).expect("sarif");
    assert_eq!(value["version"], "2.1.0");
    let result = &value["runs"][0]["results"][0];
    assert_eq!(result["ruleId"], "max_package_width");
    assert_eq!(result["level"], "error");
    assert_eq!(
        result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "backend/src/Wide.java"
    );
    assert_eq!(
        result["locations"][0]["physicalLocation"]["region"]["startLine"],
        12
    );
    assert_eq!(result["properties"]["package"], "com.example.wide");
    assert_eq!(result["properties"]["type"], "Wide");
}

#[test]
fn every_format_says_what_to_do_about_a_finding() {
    let mut report = sample_report();
    report.findings[0].remediation = Some("Move modules into a subpackage.".into());
    let render = |format| render_report(&report, format, TextDetail::Findings);
    let json = |format| serde_json::from_str::<serde_json::Value>(&render(format)).expect("json");

    let text = render(OutputFormat::Text);
    assert!(
        text.contains("\n  fix: Move modules into a subpackage.\n"),
        "{text}"
    );
    assert_eq!(
        json(OutputFormat::Json)["findings"][0]["remediation"],
        "Move modules into a subpackage."
    );
    let sarif = json(OutputFormat::Sarif);
    assert_eq!(
        sarif["runs"][0]["results"][0]["properties"]["remediation"],
        "Move modules into a subpackage."
    );
}

#[test]
fn warning_only_report_counts_warnings() {
    let report = CheckReport {
        findings: vec![Finding {
            rule_id: "max_package_depth".into(),
            severity: Severity::Warn,
            message: "depth 9 exceeds 8".into(),
            file: None,
            line: None,
            package: Some("pkg".into()),
            type_name: None,
            related: Vec::new(),
            ..Finding::default()
        }],
        ..CheckReport::default()
    };
    assert_eq!(report.error_count(), 0);
    assert_eq!(report.warn_count(), 1);
    let rendered = render_report(&report, OutputFormat::Text, TextDetail::Findings);
    assert!(rendered.contains("warn max_package_depth"));
    assert!(rendered.contains("0 error(s), 1 warning(s)"));
}

#[test]
fn text_report_includes_file_only_location() {
    let report = CheckReport {
        findings: vec![Finding {
            rule_id: "no_package_cycles".into(),
            severity: Severity::Warn,
            message: "cycle detected".into(),
            file: Some(PathBuf::from("src/a.rs")),
            line: None,
            package: Some("crate::a".into()),
            type_name: None,
            related: Vec::new(),
            ..Finding::default()
        }],
        ..CheckReport::default()
    };
    let rendered = render_report(&report, OutputFormat::Text, TextDetail::Findings);
    assert!(rendered.contains("warn no_package_cycles src/a.rs package crate::a: cycle detected"));
}
