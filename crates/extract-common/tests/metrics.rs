use extract_common::metrics_for_parsed_file;

#[test]
fn rust_comment_only_lines_are_skipped() {
    let source = "\
pub fn n() {}
// header
/* block
   comment */
let value = 1; // trailing
";
    let metrics = metrics_for_parsed_file(tree_sitter_rust::LANGUAGE.into(), source);
    assert_eq!(metrics.line_count, 5);
    assert_eq!(metrics.code_line_count, 2);
}

#[test]
fn python_hash_comments_are_skipped_and_strings_stay() {
    let source = "\
# module comment
VALUE = 1
text = \"# not a comment\"
\"\"\"
doc line
\"\"\"
";
    let metrics = metrics_for_parsed_file(tree_sitter_python::LANGUAGE.into(), source);
    assert_eq!(metrics.line_count, 6);
    assert_eq!(metrics.code_line_count, 5);
}

#[test]
fn blank_lines_still_count() {
    let source = "pub fn n() {}\n\n// only comment\n";
    let metrics = metrics_for_parsed_file(tree_sitter_rust::LANGUAGE.into(), source);
    assert_eq!(metrics.line_count, 3);
    assert_eq!(metrics.code_line_count, 2);
}

#[test]
fn empty_file_has_zero_lines() {
    let metrics = metrics_for_parsed_file(tree_sitter_rust::LANGUAGE.into(), "");
    assert_eq!(metrics.line_count, 0);
    assert_eq!(metrics.code_line_count, 0);
}
