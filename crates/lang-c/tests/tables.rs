//! Tables with `#if` lines between their rows, such as the port table of c-ares.

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, LanguageFacts, LanguageFrontend, LanguageId, SourceComment,
    SourceFile,
};
use extract_common::c_family::without_initializer_conditionals;
use lang_c::CFrontend;
use tree_sitter::Parser;

const ROWS: usize = 2_000;

/// A table whose rows stand in two groups, the first right behind the brace, with
/// a type before it and a function after it. Without `conditionals`, the lines of
/// the groups are empty.
fn port_table(conditionals: bool) -> String {
    let directive = |line: &str| if conditionals { line } else { "" }.to_string();
    let mut lines = vec![
        "struct port { char *name; char *aliases[1]; int number; char *protocol; };".to_string(),
        "static struct port ports[] = {".to_string(),
        directive("#ifdef USE_WELL_KNOWN_PORTS"),
    ];
    for row in 0..ROWS {
        if row == ROWS / 2 {
            lines.push(directive("#endif"));
            lines.push(directive("#if defined(USE_REGISTERED_PORTS)"));
        }
        lines.push(format!(
            "  {{ \"port{row}\", {{ NULL }}, {row}, \"tcp\" }},"
        ));
    }
    lines.push(directive("#endif"));
    lines.push("  { NULL, { NULL }, 0, NULL }\n};".to_string());
    lines.push("int port_count(void) { return sizeof ports / sizeof ports[0]; }\n".to_string());
    lines.join("\n")
}

fn source(contents: &str) -> SourceFile {
    SourceFile {
        path: "/project/src/ports.c".into(),
        relative_path: "src/ports.c".into(),
        language: LanguageId::c(),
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
    CFrontend.extract(&cx, &[file]).expect("extract")
}

/// What a text costs to parse and to walk: the nodes of its tree, the depth of
/// the tree, and the syntax errors that the parser had to recover from.
#[derive(Debug, PartialEq)]
struct TreeSize {
    nodes: usize,
    depth: usize,
    errors: usize,
}

fn tree_size(text: &str) -> TreeSize {
    let mut parser = Parser::new();
    let language = tree_sitter_c::LANGUAGE.into();
    parser.set_language(&language).expect("language");
    let tree = parser.parse(text, None).expect("tree");
    let mut cursor = tree.walk();
    let mut size = TreeSize {
        nodes: 0,
        depth: 0,
        errors: 0,
    };
    let mut depth = 0;
    loop {
        let node = cursor.node();
        size.nodes += 1;
        size.depth = size.depth.max(depth);
        size.errors += usize::from(node.is_error() || node.is_missing());
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return size;
            }
            depth -= 1;
        }
    }
}

/// The C grammar reads an `#ifdef` right behind the brace of a table as the end
/// of the declaration, and each row after it as a statement, with a syntax error
/// at each of its four braces and one level below the row before it. Recovering
/// from those errors took 13 times as long as the table itself.
#[test]
fn a_table_with_conditional_rows_is_no_more_work_than_its_rows() {
    let read = without_initializer_conditionals(&port_table(true)).into_owned();
    let size = tree_size(&read);
    assert_eq!(size, tree_size(&port_table(false)));
    assert_eq!(size.errors, 0);
    assert!(size.depth < 10, "{size:?}");
    // A row is 21 nodes.
    assert!(size.nodes < 22 * ROWS, "{size:?}");
}

#[test]
fn a_table_with_conditional_rows_reads_like_its_rows() {
    let facts = extract(&port_table(true));
    assert_eq!(facts.diagnostics.len(), 0);
    let types: Vec<_> = facts.types.iter().map(|ty| (&*ty.name, ty.line)).collect();
    assert_eq!(types, [("port", 1)]);
    let functions = facts.functions.iter();
    let functions: Vec<_> = functions.map(|it| (&*it.name, it.line)).collect();
    assert_eq!(functions, [("port_count", ROWS as u32 + 9)]);
    assert_eq!(facts, extract(&port_table(false)));
}

#[test]
fn the_tokens_of_a_table_with_conditional_rows_are_those_of_its_rows() {
    let tokens = CFrontend.tokens(&source(&port_table(true)));
    assert!(tokens.as_ref().is_some_and(|it| it.len() > 10 * ROWS));
    assert!(tokens == CFrontend.tokens(&source(&port_table(false))));
}

#[test]
fn the_rows_of_every_branch_are_read() {
    let facts = extract(
        "\
static const struct size sizes[] = {
#if WIDE
  { sizeof(struct wide { long a; long b; }) },
#else
  { sizeof(struct narrow { int a; }) },
#endif
};
",
    );
    assert_eq!(facts.diagnostics, []);
    let types: Vec<_> = facts.types.iter().map(|ty| (&*ty.name, ty.line)).collect();
    assert_eq!(types, [("wide", 3), ("narrow", 5)]);
}

#[test]
fn a_blanked_line_counts_as_code_and_keeps_its_comment() {
    let file = source(
        "\
int sizes[] = {
#ifdef SMALL
  1,
#endif /* SMALL */
  /* The rest. */
  2,
};
",
    );
    let metrics = CFrontend.file_metrics(&file);
    assert_eq!(
        metrics,
        FileMetrics {
            line_count: 7,
            code_line_count: 6
        }
    );
    let comment = |text: &str, line, beside_code| SourceComment {
        text: text.to_string(),
        line,
        beside_code,
    };
    assert_eq!(
        CFrontend.comments(&file),
        Some(vec![
            comment("/* SMALL */", 4, true),
            comment("/* The rest. */", 5, false)
        ])
    );
}
