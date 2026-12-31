#[path = "extract/links.rs"]
mod links;

use archmonitor_plugin_api::{ExtractContext, LanguageFrontend, LanguageId, SourceFile, TypeKind};
use lang_c::CFrontend;
use std::fs;
use std::path::{Path, PathBuf};

fn source(path: &str, contents: &str) -> SourceFile {
    SourceFile {
        path: PathBuf::from("/project").join(path),
        relative_path: PathBuf::from(path),
        language: LanguageId::c(),
        contents: contents.to_string(),
    }
}

fn extract(files: Vec<SourceFile>) -> archmonitor_plugin_api::LanguageFacts {
    let cx = ExtractContext {
        project_root: PathBuf::from("/project"),
        roots: vec![PathBuf::from("/project")],
        files: files.clone(),
        with_tests: false,
    };
    CFrontend.extract(&cx, &files).expect("extract")
}

fn fixture_root(kind: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/c")
        .join(kind)
}

fn load_fixture(kind: &str) -> (ExtractContext, Vec<SourceFile>) {
    let root = fixture_root(kind);
    let mut files = Vec::new();
    walk_sources(&root, &root, &mut files);
    let cx = ExtractContext {
        project_root: root.clone(),
        roots: vec![root.join("src"), root.join("include")],
        files: files.clone(),
        with_tests: false,
    };
    (cx, files)
}

fn walk_sources(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            walk_sources(root, &path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("c") | Some("h")
        ) {
            out.push(SourceFile {
                path: path.clone(),
                relative_path: path.strip_prefix(root).unwrap().to_path_buf(),
                language: LanguageId::c(),
                contents: fs::read_to_string(&path).unwrap(),
            });
        }
    }
}

#[test]
fn frontend_keeps_c_identity_and_headers() {
    let frontend = CFrontend;
    assert_eq!(frontend.id(), LanguageId::c());
    assert_eq!(frontend.file_extensions(), &["c", "h"]);
}

#[test]
fn directory_packages() {
    let facts = extract(vec![
        source(
            "src/app/math.c",
            "int add(int a, int b) { return a + b; }\n",
        ),
        source("include/app/math.h", "int add(int a, int b);\n"),
    ]);
    let names: Vec<_> = facts.packages.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"src/app"));
    assert!(names.contains(&"include/app"));
}

#[test]
fn relative_include_resolves_first() {
    let facts = extract(vec![
        source(
            "src/app/math.c",
            "#include \"math.h\"\nint add(void) { return 1; }\n",
        ),
        source("src/app/math.h", "int add(void);\n"),
        source("include/math.h", "int other(void);\n"),
    ]);
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/app/math.c")
            && e.to_file.as_deref() == Some(Path::new("src/app/math.h"))
    }));
}

#[test]
fn suffix_match_when_compile_commands_absent() {
    let facts = extract(vec![
        source("src/app/math.c", "#include \"app/math.h\"\n"),
        source("include/app/math.h", "struct Point { int x; };\n"),
    ]);
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/app/math.c")
            && e.to_file.as_deref() == Some(Path::new("include/app/math.h"))
    }));
}

fn targets_of(facts: &archmonitor_plugin_api::LanguageFacts, from: &str) -> Vec<String> {
    let edges = facts
        .edges
        .iter()
        .filter(|e| e.from_file == Path::new(from));
    edges
        .map(|e| e.to_file.as_ref().unwrap().display().to_string())
        .collect()
}

#[test]
fn angle_include_of_a_system_header_is_not_a_project_file() {
    let facts = extract(vec![
        source(
            "src/app/app.c",
            "#include <string.h>\n#include <time.h>\n#include <sys/stat.h>\n",
        ),
        source("src/util/string.h", "int util_len(const char *s);\n"),
        source("src/util/time.h", "long util_now(void);\n"),
        source("src/compat/sys/stat.h", "int compat_stat(void);\n"),
    ]);
    assert_eq!(targets_of(&facts, "src/app/app.c"), [""; 0]);
    let external: Vec<_> = facts.unresolved.iter().filter(|u| u.external).collect();
    let names: Vec<_> = external.iter().map(|u| u.target.as_str()).collect();
    assert_eq!(names, ["string.h", "time.h", "sys/stat.h"]);
}

#[test]
fn quoted_include_of_a_system_name_is_the_project_file() {
    let facts = extract(vec![
        source("src/util/util.c", "#include \"string.h\"\n"),
        source("src/app/app.c", "#include \"util/string.h\"\n"),
        source("src/util/string.h", "int util_len(const char *s);\n"),
    ]);
    assert_eq!(targets_of(&facts, "src/util/util.c"), ["src/util/string.h"]);
    assert_eq!(targets_of(&facts, "src/app/app.c"), ["src/util/string.h"]);
}

#[test]
fn angle_include_of_a_project_header_resolves_by_suffix() {
    let facts = extract(vec![
        source(
            "src/app/app.c",
            "#include <mylib/api.h>\n#include <config.h>\n#include <mylib/string.h>\n",
        ),
        source("include/mylib/api.h", "void api(void);\n"),
        source("include/mylib/string.h", "void str(void);\n"),
        source("config.h", "#define HAVE_API 1\n"),
    ]);
    assert_eq!(
        targets_of(&facts, "src/app/app.c"),
        ["include/mylib/api.h", "config.h", "include/mylib/string.h"]
    );
}

#[test]
fn a_header_name_in_two_directories_needs_its_directory() {
    let facts = extract(vec![
        source(
            "src/app/app.c",
            "#include \"util.h\"\n#include \"net/util.h\"\n#include <disk\\util.h>\n",
        ),
        source("src/net/util.h", "void net(void);\n"),
        source("src/disk/util.h", "void disk(void);\n"),
    ]);
    assert_eq!(
        targets_of(&facts, "src/app/app.c"),
        ["src/net/util.h", "src/disk/util.h"]
    );
    let unresolved: Vec<_> = facts.unresolved.iter().map(|u| u.target.as_str()).collect();
    assert_eq!(unresolved, ["util.h"]);
}

#[test]
fn suffix_match_starts_at_a_path_separator() {
    let facts = extract(vec![
        source(
            "src/app/app.c",
            "#include \"util.h\"\n#include \"net/tcp.h\"\n#include <../net/tcp.h>\n#include \"../ethernet/tcp.h\"\n",
        ),
        source("src/lib/my_util.h", "void util(void);\n"),
        source("src/ethernet/tcp.h", "void tcp(void);\n"),
    ]);
    assert_eq!(targets_of(&facts, "src/app/app.c"), ["src/ethernet/tcp.h"]);
    let unresolved: Vec<_> = facts.unresolved.iter().map(|u| u.target.as_str()).collect();
    assert_eq!(unresolved, ["util.h", "net/tcp.h", "../net/tcp.h"]);
}

#[test]
fn nested_structs_and_unions() {
    let facts = extract(vec![source(
        "src/app/shape.c",
        r#"
struct Outer {
    struct Inner { int x; } inner;
    union Value { int i; float f; } value;
};

void f(void) {
    struct Local { int y; };
}
"#,
    )]);
    let inner = facts.types.iter().find(|t| t.name == "Inner").unwrap();
    assert!(inner.is_nested);
    assert_eq!(inner.kind, TypeKind::Struct);
    assert_eq!(inner.qualified_name, "Outer.Inner");
    let value = facts.types.iter().find(|t| t.name == "Value").unwrap();
    assert!(value.is_nested);
    assert_eq!(value.kind, TypeKind::Union);
    let local = facts.types.iter().find(|t| t.name == "Local").unwrap();
    assert!(local.nested_in_function);
    assert!(facts.implementations.is_empty());
    assert!(facts.injections.is_empty());
}

#[test]
fn a_struct_with_a_macro_before_its_name_is_a_type() {
    let facts = extract(vec![source(
        "src/app/point.h",
        r"#define PACKED __attribute__((packed))
struct PACKED point {
    int x;
    union PACKED value { int i; float f; } v;
};
typedef struct PACKED pair { int a; int b; } pair_t;
union PACKED word { int i; char c[4]; };
struct point origin = { 0 };
struct point make_point(int x) {
    struct point p = { x };
    return p;
}
",
    )]);
    let types = facts.types.iter();
    let types: Vec<_> = types
        .map(|t| (&*t.qualified_name, t.kind, t.line))
        .collect();
    assert_eq!(
        types,
        [
            ("point", TypeKind::Struct, 2),
            ("point.value", TypeKind::Union, 4),
            ("pair", TypeKind::Struct, 6),
            ("word", TypeKind::Union, 7),
        ]
    );
    let functions: Vec<_> = facts.functions.iter().map(|f| &*f.name).collect();
    assert_eq!(functions, ["make_point"]);
    assert_eq!(facts.diagnostics, []);
}

#[test]
fn typedef_anonymous_struct_is_recorded() {
    let facts = extract(vec![source(
        "include/app/point.h",
        "typedef struct { int x; int y; } Point;\n",
    )]);
    assert!(facts
        .types
        .iter()
        .any(|t| t.name == "Point" && t.kind == TypeKind::Struct));
}

#[test]
fn unresolved_and_external_includes() {
    let facts = extract(vec![source(
        "src/main.c",
        "#include <stdio.h>\n#include \"missing/header.h\"\n",
    )]);
    assert!(facts.edges.is_empty());
    let stdio = facts
        .unresolved
        .iter()
        .find(|u| u.target == "stdio.h")
        .unwrap();
    assert!(stdio.external);
    let missing = facts
        .unresolved
        .iter()
        .find(|u| u.target == "missing/header.h")
        .unwrap();
    assert!(!missing.external);
}

#[test]
fn header_files_are_accepted() {
    let facts = extract(vec![
        source(
            "include/app/api.h",
            "#include \"app/types.h\"\nstruct Api { int id; };\n",
        ),
        source("include/app/types.h", "struct Types { int n; };\n"),
    ]);
    assert!(facts.types.iter().any(|t| t.name == "Api"));
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("include/app/api.h")
            && e.to_file.as_deref() == Some(Path::new("include/app/types.h"))
    }));
}

#[test]
fn partial_parse_recovers_facts() {
    let facts = extract(vec![source(
        "src/broken.c",
        "struct Good { int x; };\nstruct Broken {\n",
    )]);
    assert!(facts
        .diagnostics
        .iter()
        .any(|d| d.file == Path::new("src/broken.c")));
    assert!(facts.types.iter().any(|t| t.name == "Good"));
}

#[test]
fn pass_fixture_uses_compile_commands_include_paths() {
    let (cx, files) = load_fixture("pass");
    let facts = CFrontend.extract(&cx, &files).unwrap();
    assert!(facts.packages.iter().any(|p| p.name == "src/app"));
    assert!(facts.edges.iter().any(|e| {
        e.from_file == Path::new("src/app/math.c")
            && e.to_file.as_deref() == Some(Path::new("include/app/math.h"))
    }));
    assert!(facts.types.iter().any(|t| t.name == "Point"));
}

#[test]
fn extracts_function_metrics() {
    let facts = extract(vec![source(
        "src/app.c",
        "int work(int n) { if (n > 0 && n < 3) { return n; } return 0; }\n",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

#[test]
fn fail_fixture_records_nested_and_unresolved() {
    let (cx, files) = load_fixture("fail");
    let facts = CFrontend.extract(&cx, &files).unwrap();
    assert!(facts.types.iter().any(|t| t.is_nested));
    assert!(facts
        .unresolved
        .iter()
        .any(|u| u.target.contains("missing")));
}
