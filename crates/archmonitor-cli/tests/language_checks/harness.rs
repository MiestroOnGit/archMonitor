use archmonitor_core::{CheckFacade, CheckOptions, CheckReport, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expect {
    Finding,
    Clean,
}

#[derive(Clone, Debug)]
pub struct Case {
    pub language: &'static str,
    pub rule: &'static str,
    pub name: &'static str,
    pub expect: Expect,
    pub config: String,
    pub files: Vec<(String, String)>,
}

pub fn case(
    language: &'static str,
    rule: &'static str,
    name: &'static str,
    expect: Expect,
    roots: &[&str],
    rule_yaml: &str,
    files: Vec<(String, String)>,
) -> Case {
    Case {
        language,
        rule,
        name,
        expect,
        config: config_yaml(roots, rule_yaml),
        files,
    }
}

pub fn config_yaml(roots: &[&str], rule_yaml: &str) -> String {
    let roots_line = if roots.is_empty() {
        String::new()
    } else {
        format!("roots: [{}]\n", roots.join(", "))
    };
    format!("version: 1\n{roots_line}severity: error\nrules:\n{rule_yaml}")
}

pub fn file(path: &str, contents: impl Into<String>) -> (String, String) {
    (path.to_string(), contents.into())
}

pub fn comment_lines(prefix: &str, count: usize) -> String {
    (0..count)
        .map(|index| format!("{prefix} line {index}\n"))
        .collect()
}

pub fn repeated_lines(line: &str, count: usize) -> String {
    (0..count).map(|_| format!("{line}\n")).collect()
}

pub fn brace_function(header: &str, body_line: &str, body_lines: usize) -> String {
    let mut out = format!("{header} {{\n");
    for _ in 0..body_lines {
        out.push_str(body_line);
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

pub fn indent_function(header: &str, body_line: &str, body_lines: usize) -> String {
    let mut out = format!("{header}\n");
    for _ in 0..body_lines {
        out.push_str(body_line);
        out.push('\n');
    }
    out
}

pub fn nested_brace_ifs(header: &str, depth: usize, indent: &str) -> String {
    let mut out = format!("{header} {{\n");
    for level in 0..depth {
        out.push_str(&indent.repeat(level + 1));
        out.push_str("if (n > ");
        out.push_str(&level.to_string());
        out.push_str(") {\n");
    }
    out.push_str(&indent.repeat(depth + 1));
    out.push_str("return n;\n");
    for level in (0..depth).rev() {
        out.push_str(&indent.repeat(level + 1));
        out.push_str("}\n");
    }
    out.push_str(indent);
    out.push_str("return 0;\n}\n");
    out
}

pub fn nested_indent_ifs(header: &str, depth: usize) -> String {
    let mut out = format!("{header}\n");
    for level in 0..depth {
        out.push_str(&"    ".repeat(level + 1));
        out.push_str("if n > ");
        out.push_str(&level.to_string());
        out.push_str(":\n");
    }
    out.push_str(&"    ".repeat(depth + 1));
    out.push_str("return n\n");
    out.push_str("    return 0\n");
    out
}

pub fn cyclo_brace_ifs(header: &str, branches: usize, indent: &str) -> String {
    let mut out = format!("{header} {{\n");
    for value in 1..=branches {
        out.push_str(indent);
        out.push_str("if (n == ");
        out.push_str(&value.to_string());
        out.push_str(") { return ");
        out.push_str(&value.to_string());
        out.push_str("; }\n");
    }
    out.push_str(indent);
    out.push_str("return 0;\n}\n");
    out
}

pub fn cyclo_indent_ifs(header: &str, branches: usize) -> String {
    let mut out = format!("{header}\n");
    for value in 1..=branches {
        out.push_str("    if n == ");
        out.push_str(&value.to_string());
        out.push_str(":\n        return ");
        out.push_str(&value.to_string());
        out.push('\n');
    }
    out.push_str("    return 0\n");
    out
}

pub fn run_case(case: &Case) -> CheckReport {
    let dir = TempDir::new().expect("temp project");
    write_project(dir.path(), case);
    let facade = CheckFacade::new(frontends());
    facade
        .check(&CheckOptions {
            project_root: dir.path().to_path_buf(),
            config_path: None,
            format: OutputFormat::Text,
            scip_indexes: Vec::new(),
        })
        .unwrap_or_else(|err| panic!("{} {} {}: {err}", case.language, case.rule, case.name))
}

pub fn assert_case(case: &Case) {
    let report = run_case(case);
    let hits: Vec<_> = report
        .findings
        .iter()
        .filter(|finding| finding.rule_id == case.rule)
        .collect();
    match case.expect {
        Expect::Finding => assert!(
            !hits.is_empty(),
            "{} {} {} expected a finding, got {:?}\nunresolved: {:?}\ndiagnostics: {:?}",
            case.language,
            case.rule,
            case.name,
            report.findings,
            report.unresolved,
            report.diagnostics
        ),
        Expect::Clean => assert!(
            hits.is_empty(),
            "{} {} {} expected no finding, got {hits:?}",
            case.language,
            case.rule,
            case.name
        ),
    }
}

pub fn run_cases(cases: &[Case]) {
    let mut failures = Vec::new();
    for case in cases {
        if let Err(err) = std::panic::catch_unwind(|| assert_case(case)) {
            failures.push(format!(
                "{} {} {}: {}",
                case.language,
                case.rule,
                case.name,
                panic_message(err)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn write_project(root: &std::path::Path, case: &Case) {
    fs::write(root.join("archmonitor.yaml"), &case.config).expect("write config");
    for (relative, contents) in &case.files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, contents).expect("write source");
    }
}

fn frontends() -> Vec<Box<dyn LanguageFrontend>> {
    vec![
        Box::new(lang_java::JavaFrontend),
        Box::new(lang_csharp::CSharpFrontend),
        Box::new(lang_go::GoFrontend),
        Box::new(lang_kotlin::KotlinFrontend),
        Box::new(lang_typescript::TypeScriptFrontend),
        Box::new(lang_javascript::JavaScriptFrontend),
        Box::new(lang_python::PythonFrontend),
        Box::new(lang_c::CFrontend),
        Box::new(lang_cpp::CppFrontend),
        Box::new(lang_rust::RustFrontend),
        Box::new(lang_stub::StubFrontend),
    ]
}

fn panic_message(err: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = err.downcast_ref::<String>() {
        return message.clone();
    }
    if let Some(message) = err.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    "case panicked".into()
}
