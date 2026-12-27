//! Tables with `#if` lines between their rows.

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, LanguageFacts, LanguageFrontend, LanguageId, SourceComment,
    SourceFile,
};
use lang_cpp::CppFrontend;

/// A table whose rows depend on a macro. Without `conditionals`, the lines of
/// the directives are empty.
fn ports(conditionals: bool) -> String {
    let text = "\
struct Port { const char* name; int number; };
static const Port ports[] = {
#if defined(USE_WELL_KNOWN_PORTS)
  {\"tcpmux\", 1},
  {\"echo\", 7},
#else
  {\"none\", 0},
#endif // USE_WELL_KNOWN_PORTS
};
class Registry {
public:
    int count() const { return sizeof ports / sizeof ports[0]; }
};
";
    if conditionals {
        return text.to_string();
    }
    let lines = text.lines();
    let lines = lines.map(|line| if line.starts_with('#') { "" } else { line });
    lines.map(|line| format!("{line}\n")).collect()
}

fn source(contents: &str) -> SourceFile {
    SourceFile {
        path: "/project/src/ports.cpp".into(),
        relative_path: "src/ports.cpp".into(),
        language: LanguageId::cpp(),
        contents: contents.to_string(),
    }
}

fn extract(contents: &str) -> LanguageFacts {
    let file = source(contents);
    let cx = ExtractContext {
        project_root: "/project".into(),
        roots: vec!["/project".into()],
        files: vec![file.clone()],
        with_tests: false,
    };
    CppFrontend.extract(&cx, &[file]).expect("extract")
}

#[test]
fn a_table_with_conditional_rows_reads_like_its_rows() {
    let facts = extract(&ports(true));
    assert_eq!(facts.diagnostics, []);
    let types: Vec<_> = facts.types.iter().map(|ty| (&*ty.name, ty.line)).collect();
    assert_eq!(types, [("Port", 1), ("Registry", 10)]);
    let functions = facts.functions.iter();
    let functions: Vec<_> = functions.map(|it| (&*it.name, it.line)).collect();
    assert_eq!(functions, [("count", 12)]);
    assert_eq!(facts, extract(&ports(false)));
}

#[test]
fn the_tokens_of_a_table_with_conditional_rows_are_those_of_its_rows() {
    let tokens = CppFrontend.tokens(&source(&ports(true)));
    assert!(tokens.as_ref().is_some_and(|it| !it.is_empty()));
    assert_eq!(tokens, CppFrontend.tokens(&source(&ports(false))));
}

#[test]
fn a_blanked_line_counts_as_code_and_keeps_its_comment() {
    let file = source(&ports(true));
    let metrics = CppFrontend.file_metrics(&file);
    assert_eq!(
        metrics,
        FileMetrics {
            line_count: 13,
            code_line_count: 13
        }
    );
    let comments = CppFrontend.comments(&file);
    assert_eq!(
        comments,
        Some(vec![SourceComment {
            text: "// USE_WELL_KNOWN_PORTS".to_string(),
            line: 8,
            beside_code: true
        }])
    );
}
