use super::wire::Value;
use super::{BoundScip, Document, Encoding, Occurrence, Scip};
use archmonitor_plugin_api::{LanguageId, Site, SourceFile, SourceLinks};
use std::path::Path;

fn file(path: &str, content: &str) -> SourceFile {
    SourceFile {
        contents: content.into(),
        path: Path::new("/repo").join(path),
        relative_path: path.into(),
        language: LanguageId::typescript(),
    }
}

fn site(file: &str, start: usize, end: usize) -> Site {
    Site::new(Path::new(file), start..end)
}

fn token(symbol: usize, start: u32, end: u32, roles: u32) -> Occurrence {
    Occurrence {
        line: 0,
        column: start,
        end: (0, end),
        roles,
        symbol,
    }
}

fn bind<'a>(index: &'a Scip, files: &'a [SourceFile]) -> BoundScip<'a> {
    BoundScip::bind(index, Path::new("/repo"), files, |_| true)
}

#[test]
fn typed_ranges_win_in_both_orders_and_columns_must_be_on_boundaries() {
    let mut index = Scip::default();
    let document = Document::default();
    let packed = [10, 3, 0, 1, 4, 18, 1, b'A'];
    let one_line = [66, 4, 16, 2, 24, 5];
    let multiple = [74, 6, 16, 2, 24, 1, 32, 5];
    for (typed, end) in [(&one_line[..], (0, 5)), (&multiple[..], (1, 5))] {
        for bytes in [[typed, &packed].concat(), [&packed, typed].concat()] {
            let item = index
                .occurrence(Value::Bytes(&bytes), &document.scope())
                .unwrap()
                .unwrap();
            assert_eq!((item.line, item.column, item.end), (0, 2, end));
        }
    }
    let text = "🦀X";
    assert_eq!(Encoding::Utf16.byte_in(text, 1), None);
    for (encoding, col) in [
        (Encoding::Utf8, 4),
        (Encoding::Utf16, 2),
        (Encoding::Utf32, 1),
    ] {
        assert_eq!(encoding.byte_in(text, col), Some(4));
    }
}

fn type_index() -> Scip {
    let mut index = Scip::default();
    index.roots.push("/repo".into());
    let class = index.symbol("A#".into(), "");
    let contract = index.symbol("B#".into(), "");
    index.documents.push(Document {
        path: "main".into(),
        occurrences: vec![token(class, 0, 1, 1), token(contract, 2, 3, 0)],
        ..Document::default()
    });
    index.documents.push(Document {
        path: "base".into(),
        occurrences: vec![token(contract, 0, 1, 1)],
        ..Document::default()
    });
    index
}

#[test]
fn type_relationships_are_distinct_from_reference_families() {
    let files = [file("main", "A T"), file("base", "B")];
    for (flag, implements, usage) in [
        (2, false, true),
        (3, true, true),
        (4, false, false),
        (5, false, true),
    ] {
        let mut index = type_index();
        let info = [10, 2, b'A', b'#', 34, 6, 10, 2, b'B', b'#', flag << 3, 1];
        index
            .add_information(Value::Bytes(&info), "", Some(0))
            .unwrap();
        assert_eq!(index.relations[0].joins_uses(), usage);
        let bound = bind(&index, &files);
        let target = site("base", 0, 1);
        let parents = bound.implementation_targets(&site("main", 0, 1));
        assert_eq!(
            parents,
            implements
                .then_some(target.clone())
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert_eq!(bound.definition(&site("main", 2, 3)), Some(target));
        assert_eq!(bound.module_file(&site("main", 2, 3)), None);
        assert_eq!(bound.definition(&site("main", 1, 3)), None);
    }
}

#[test]
fn duplicated_evidence_agrees_but_conflicting_targets_are_ignored() {
    let files = [file("main", "A T"), file("base", "B"), file("other", "B")];
    let mut index = type_index();
    index.documents.extend(index.documents.clone());
    let name = site("main", 2, 3);
    assert_eq!(
        bind(&index, &files).definition(&name),
        Some(site("base", 0, 1))
    );
    index.documents[3].path = "other".into();
    assert_eq!(bind(&index, &files).definition(&name), None);
    index.documents[3].index = 1;
    index.documents[2].index = 1;
    index.roots.push("/repo".into());
    assert_eq!(bind(&index, &files).definition(&name), None);
}

#[test]
fn exact_source_text_can_explain_synthetic_kotlin_methods() {
    let files = [file("main", "A T"), file("base", "B")];
    let mut index = type_index();
    let id = index.symbol("B#toString().".into(), "");
    let base = &mut index.documents[1];
    base.occurrences.push(token(id, 0, 1, 1));
    base.text = "B".into();
    let name = site("main", 2, 3);
    assert!(bind(&index, &files).definition(&name).is_some());
    index.documents[1].text = "C".into();
    assert!(bind(&index, &files).definition(&name).is_none());
    index.documents[1].text = "B".into();
    index.documents[1].occurrences[0].end = (0, 3);
    assert!(bind(&index, &files).definition(&name).is_none());
}

#[test]
fn only_a_module_occurrence_can_select_an_entry_file() {
    for name in [
        "cxx . . $ `<file>/header.h`/",
        "scip-python python demo . pkg/__init__:",
    ] {
        let mut index = type_index();
        let module = index.symbol(name.into(), "");
        index.documents[0].occurrences.push(token(module, 4, 9, 0));
        index.documents[1].occurrences.push(token(module, 0, 0, 1));
        let files = [file("main", "A T 'pkg'"), file("base", "B")];
        let links = bind(&index, &files);
        assert_eq!(links.module_file(&site("main", 4, 9)), Some("base".into()));
        assert!(links.module_file(&site("main", 2, 3)).is_none());
    }
}

#[test]
fn a_module_range_may_end_at_the_start_of_the_empty_last_line() {
    let mut index = type_index();
    index.documents[1].occurrences[0].end = (1, 0);
    let files = [file("main", "A T"), file("base", "B\n")];
    assert!(bind(&index, &files).stale.is_empty());
}

#[test]
fn stale_reexports_disable_type_links_only_in_their_own_index() {
    let files = [file("main", "A T"), file("base", "B"), file("common", "C")];
    let mut index = type_index();
    let name = site("main", 2, 3);
    let fresh = index.documents.clone();
    index.documents.push(Document {
        path: "common".into(),
        occurrences: vec![token(0, 0, 5, 1)],
        ..Document::default()
    });
    assert_eq!(bind(&index, &files).definition(&name), None);
    index.roots.push("/repo".into());
    for mut doc in fresh {
        doc.index = 1;
        index.documents.push(doc);
    }
    assert_eq!(
        bind(&index, &files).definition(&name),
        Some(site("base", 0, 1))
    );
}

#[test]
fn a_new_module_can_shadow_an_unchanged_entry_point() {
    let index = type_index();
    let files = [
        file("main.ts", "A T"),
        file("generated/common/index.ts", "B"),
    ];
    let mut other = files.to_vec();
    other.push(file("src/common.ts", "C"));
    let mut old = bind(&index, &files);
    old.compare_with(&other);
    let mut new = bind(&index, &other);
    new.compare_with(&files);
    assert!(!old.shared_module(0, 1));
    assert!(!new.shared_module(0, 1));
}

#[test]
fn declarations_preserve_parts_without_picking_one() {
    let mut index = type_index();
    index.documents.push(Document {
        path: "part".into(),
        occurrences: vec![token(1, 0, 1, 1)],
        ..Document::default()
    });
    let files = [file("main", "A T"), file("part", "B"), file("base", "B")];
    let bound = bind(&index, &files);
    let name = site("main", 2, 3);
    assert_eq!(bound.definition(&name), None);
    assert_eq!(
        bound.declarations(&name),
        [site("part", 0, 1), site("base", 0, 1)]
    );
}

#[test]
fn a_tie_between_two_foreign_roots_gives_no_coverage() {
    let mut index = type_index();
    index.roots[0] = "/elsewhere/code".into();
    let files = [file("main", "A T"), file("code/main", "A T")];
    let bound = bind(&index, &files);
    assert!(bound.coverage().covered.is_empty());
    assert!(bound.places.is_empty());
}
