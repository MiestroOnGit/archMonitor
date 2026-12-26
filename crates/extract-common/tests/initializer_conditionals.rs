//! `#if` lines between the elements of an initializer are blanked out, and no
//! others.

use extract_common::c_family::without_initializer_conditionals;
use std::borrow::Cow;

/// The numbers of the lines that are blanked out, counted from 1.
fn blanked_lines(text: &str) -> Vec<usize> {
    let blanked = without_initializer_conditionals(text);
    assert_eq!(blanked.len(), text.len(), "{text}");
    let lines = text.split('\n').zip(blanked.split('\n')).enumerate();
    lines
        .filter(|(_, (before, after))| before != after)
        .map(|(index, (before, after))| {
            assert_eq!(before.len(), after.len(), "{text}");
            index + 1
        })
        .collect()
}

/// The text with the first of each part replaced by spaces.
fn with_blanks(text: &str, parts: &[&str]) -> String {
    let mut text = text.to_string();
    for part in parts {
        assert!(text.contains(part), "{part}");
        text = text.replacen(part, &" ".repeat(part.len()), 1);
    }
    text
}

#[test]
fn conditional_lines_between_rows_are_blanked() {
    let text = "\
static struct entry table[] = {
#ifdef USE_WELL_KNOWN
  { \"tcpmux\", { NULL }, 1, \"tcp\" },
#  elif defined(USE_OTHER)
  { \"other\", { NULL }, 2, \"tcp\" },
#else
  { \"none\", { NULL }, 0, \"tcp\" },
#endif /* USE_WELL_KNOWN */
  { NULL, { NULL }, 0, NULL }
};
";
    let expected = with_blanks(
        text,
        &[
            "#ifdef USE_WELL_KNOWN",
            "#  elif defined(USE_OTHER)",
            "#else",
            "#endif",
        ],
    );
    assert_eq!(without_initializer_conditionals(text), expected);
}

#[test]
fn a_condition_over_several_lines_is_blanked_and_its_comments_stay() {
    let text = "\
int sizes[] = {
  1,
#if defined(A) && /* first */ \\
    defined(B) // second
  2,
#endif
};
";
    let parts = ["#if defined(A) &&", "\\", "defined(B)", "#endif"];
    let expected = with_blanks(text, &parts);
    assert_eq!(without_initializer_conditionals(text), expected);
    let windows = text.replace('\n', "\r\n");
    let blanked = without_initializer_conditionals(&windows);
    assert_eq!(blanked, expected.replace('\n', "\r\n"));
}

#[test]
fn conditionals_in_nested_and_in_local_initializers_are_blanked() {
    for (text, lines) in [
        (
            "struct s all[] = {\n  { 1,\n#ifdef A\n    2,\n#endif\n  },\n};\n",
            vec![3, 5],
        ),
        (
            "struct s one = {\n  .list = {\n#if A > 1\n    2,\n#endif\n  },\n};\n",
            vec![3, 5],
        ),
        (
            "int f(void) {\n  int local[] = {\n#ifndef A\n    1,\n#endif\n  };\n  return local[0];\n}\n",
            vec![3, 5],
        ),
        // A group inside a group.
        (
            "int t[] = {\n#ifdef A\n# ifdef B\n  1,\n# endif\n  2,\n#endif\n};\n",
            vec![2, 3, 5, 7],
        ),
        // Text that only looks like a brace or a directive.
        (
            "char open = '{'; const char *s = \"}{{\"; /* { */ // {\nint big = 1'000'000;\nint t[] = {\n#ifdef A\n  '}', \"#endif\",\n#endif\n};\n",
            vec![4, 6],
        ),
        (
            "const char *raw = R\"x(\n#ifdef {\n)x\";\nint t[] = {\n#ifdef A\n  1,\n#endif\n};\n",
            vec![5, 7],
        ),
    ] {
        assert_eq!(blanked_lines(text), lines, "{text}");
    }
}

#[test]
fn conditionals_outside_initializers_stay() {
    for text in [
        "#ifndef GUARD_H\n#define GUARD_H\nint x;\n#endif\n",
        "void f(void) {\n#ifdef A\n  g();\n#endif\n}\n",
        "struct s {\n#ifdef A\n  int a;\n#endif\n};\n",
        "enum e {\n#ifdef A\n  A = 1,\n#endif\n  B\n};\n",
        "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint x;\n#ifdef __cplusplus\n}\n#endif\n",
        // The body of a lambda is code, also in a table.
        "handler all[] = {\n  [](int x) {\n#ifdef A\n    log(x);\n#endif\n    return x;\n  },\n};\n",
        // No initializer starts in a string, a character, a comment, or a macro.
        "const char *s = \"= {\";\n#ifdef A\nint x;\n#endif\n",
        "char c = '{';\n#ifdef A\nint x;\n#endif\n",
        "int x; /* = { */\n#ifdef A\nint y;\n#endif\n",
        "#define OPEN = {\n#ifdef A\nint y;\n#endif\n",
        "const char *raw = R\"(= {)\";\n#ifdef A\nint y;\n#endif\n",
    ] {
        let read = without_initializer_conditionals(text);
        assert!(matches!(read, Cow::Borrowed(_)), "{text}");
    }
}

#[test]
fn other_directives_in_an_initializer_stay() {
    let text = "\
int t[] = {
#define ROW(n) n,
#include \"rows.def\"
#pragma pack(1)
  ROW(1)
#undef ROW
};
";
    assert_eq!(blanked_lines(text), [0; 0]);
}

#[test]
fn a_group_that_does_not_lie_in_one_initializer_stays() {
    for text in [
        // Each branch opens the table.
        "#ifdef A\nint t[] = {\n#else\nlong t[] = {\n#endif\n  1,\n};\n",
        // Each branch closes it.
        "int t[] = {\n  1,\n#ifdef A\n  2 };\n#else\n  3 };\n#endif\n",
        // The group moves on to the next table.
        "int t[] = {\n#ifdef A\n  1 };\nint u[] = {\n#endif\n  2 };\n",
        "int t[] = {\n#ifdef A\n  1,\n};\n",
    ] {
        assert_eq!(blanked_lines(text), [0; 0], "{text}");
    }
}

#[test]
fn branches_that_open_the_same_block_count_once() {
    for (text, lines) in [
        (
            "void f(void) {\n#ifdef A\n  if (a) {\n#else\n  if (b) {\n#endif\n    g();\n  }\n}\nint t[] = {\n#ifdef A\n  1,\n#endif\n};\n",
            vec![11, 13],
        ),
        // The table itself has a head for each branch.
        (
            "#ifdef A\nint t[] = {\n#else\nlong t[] = {\n#endif\n#ifdef B\n  1,\n#endif\n};\n",
            vec![6, 8],
        ),
        (
            "void f(void) {\n  if (a) {\n#ifdef A\n  } else if (b) {\n#else\n  } else {\n#endif\n  }\n  int t[] = {\n#ifdef A\n    1,\n#endif\n  };\n}\n",
            vec![10, 12],
        ),
    ] {
        assert_eq!(blanked_lines(text), lines, "{text}");
    }
}

#[test]
fn braces_that_do_not_pair_up_leave_the_file_as_it_is() {
    for text in [
        "void f(void) {\nint t[] = {\n#ifdef A\n  1,\n#endif\n};\n",
        "int t[] = {\n#ifdef A\n  1,\n#endif\n};\n}\n",
        // Only the first branch closes the block.
        "void f(void) {\n#ifdef A\n}\n#else\n#endif\nint t[] = {\n#ifdef A\n  1,\n#endif\n};\n}\n",
    ] {
        assert_eq!(blanked_lines(text), [0; 0], "{text}");
    }
}
