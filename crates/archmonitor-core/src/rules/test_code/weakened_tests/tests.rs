use super::{weakened, Touched, Weakened};
use crate::graph::Earlier;
use crate::{
    ArchGraph, ConfigFormat, GraphFunction, History, LoadedConfig, Past, PolicyIndex, RawConfig,
};
use archmonitor_plugin_api::{AssertionFact, LanguageId, Site, Strength, TestFact};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Debug)]
struct UnusedHistory;

impl History for UnusedHistory {
    fn read(&self) -> Result<&Past, String> {
        unreachable!()
    }
}

fn policies() -> PolicyIndex {
    PolicyIndex::new(LoadedConfig {
        path: "archmonitor.yaml".into(),
        format: ConfigFormat::Yaml,
        ignored_toml: None,
        raw: RawConfig::default(),
        exclude_patterns: vec![],
        nested: vec![],
    })
}

fn reports(before: ArchGraph, after: &ArchGraph, moved: &[(&str, &str)], how: &str) -> bool {
    let earlier = Earlier {
        graph: Rc::new(before),
        renames: moved
            .iter()
            .map(|(a, b)| (PathBuf::from(a), PathBuf::from(b)))
            .collect(),
        history: Rc::new(UnusedHistory),
    };
    let policies = policies();
    let touched = Touched::between(&earlier, after, &policies);
    let rows = weakened(&touched).unwrap();
    rows.iter()
        .filter_map(|row| Weakened::read(row))
        .any(|finding| finding.name == "test_total" && finding.how == how)
}

fn declaration(file: &str, name: &str, signature: &str, at: usize) -> GraphFunction {
    GraphFunction {
        file: file.into(),
        language: LanguageId::python(),
        line: 1,
        name: name.into(),
        scope: Some("tests".into()),
        line_count: 1,
        nesting_depth: 0,
        cyclomatic_complexity: 1,
        declaration: Some((at..at + name.len(), signature.into())),
    }
}

fn test(file: &str, name: &str, asserts: bool) -> TestFact {
    let mut fact: TestFact = serde_json::from_value(serde_json::json!({
        "name":name, "file":file, "scope":"tests","line":1,"is_test":name=="test_total"
    }))
    .unwrap();
    fact.declaration = Some(0..name.len());
    if asserts {
        fact.assertions.push(AssertionFact {
            line: 2,
            text: format!("assert {name} == 1"),
            strength: Strength::Value,
        });
    }
    fact
}

fn call(test: &mut TestFact, name: &str, file: &str, target: &str) {
    let start = 30 + test.call_sites.len() * 10;
    test.add_call_site(name.into(), start..start + name.len(), None, false);
    test.call_sites.last_mut().unwrap().target = Some(Site::new(Path::new(file), 0..target.len()));
    if !test.calls.iter().any(|call| call == name) {
        test.calls.push(name.into());
    }
}

fn helpers(asserts: bool, calls: &[&str]) -> ArchGraph {
    let mut graph = ArchGraph::default();
    let mut root = test("case.py", "test_total", false);
    for file in calls {
        call(&mut root, "check", file, "verify");
    }
    let mut first = test("a.py", "verify", asserts);
    call(&mut first, "again", "a.py", "verify");
    let second = test("b.py", "verify", true);
    for file in ["a.py", "b.py"] {
        graph.functions.push(declaration(file, "verify", "()", 0));
    }
    graph
        .tests
        .insert(LanguageId::python(), vec![root, first, second]);
    graph
}

#[test]
fn follows_a_recursive_aliased_helper_from_an_unchanged_test() {
    let before = helpers(true, &["a.py"]);
    let after = helpers(false, &["a.py"]);
    assert!(reports(before, &after, &[], "asserts nothing"));
}

#[test]
fn two_identical_spellings_can_call_different_helpers() {
    let before = helpers(true, &["a.py", "b.py"]);
    let after = helpers(false, &["a.py", "b.py"]);
    assert!(!reports(before, &after, &[], "asserts nothing"));
}

#[test]
fn handles_retargeting_and_symmetric_fallback_in_a_moved_test() {
    let before = helpers(false, &["b.py"]);
    let mut after = helpers(false, &["a.py"]);
    let moved = [("case.py", "renamed.py")];
    let tests = after.tests.get_mut(&LanguageId::python()).unwrap();
    tests[0].file = "renamed.py".into();
    assert!(reports(before.clone(), &after, &moved, "asserts nothing"));
    after.tests.get_mut(&LanguageId::python()).unwrap()[0].call_sites[0].target = None;
    assert!(!reports(before, &after, &moved, "asserts nothing"));
}

#[test]
fn a_removed_overload_is_not_a_surviving_sibling_even_in_a_renamed_file() {
    let mut before = ArchGraph::default();
    let mut root = test("case.py", "test_total", true);
    call(&mut root, "pay", "old.py", "pay");
    before.tests.insert(LanguageId::python(), vec![root]);
    before
        .functions
        .push(declaration("old.py", "pay", "(x:int)", 0));
    let mut after = ArchGraph::default();
    after
        .functions
        .push(declaration("new.py", "pay", "(x:str)", 0));
    let moved = [("old.py", "new.py")];
    assert!(!reports(before.clone(), &after, &moved, "removed"));
    after
        .functions
        .push(declaration("new.py", "pay", "(x:int)", 40));
    assert!(reports(before, &after, &moved, "removed"));
}

#[test]
fn a_production_call_does_not_borrow_a_same_named_helpers_assertion() {
    let mut before = helpers(true, &["a.py"]);
    let mut after = helpers(true, &["prod.py"]);
    for graph in [&mut before, &mut after] {
        graph
            .functions
            .push(declaration("prod.py", "verify", "()", 0));
        let root = &mut graph.tests.get_mut(&LanguageId::python()).unwrap()[0];
        root.calls[0] = "verify".into();
        root.call_sites[0].name = "verify".into();
    }
    assert!(reports(before, &after, &[], "asserts nothing"));
}

fn chain(depth: usize, asserts: bool) -> ArchGraph {
    let mut graph = ArchGraph::default();
    let mut tests = vec![test("case.py", "test_total", false)];
    for i in 0..depth {
        let path = format!("helper{i}.py");
        let name = format!("helper{i}");
        call(tests.last_mut().unwrap(), "alias", &path, &name);
        graph.functions.push(declaration(&path, &name, "()", 0));
        tests.push(test(&path, &name, asserts && i == depth - 1));
    }
    graph.tests.insert(LanguageId::python(), tests);
    graph
}

#[test]
fn follows_exact_helper_calls_beyond_the_heuristic_depth_limit() {
    assert!(reports(
        chain(15, true),
        &chain(15, false),
        &[],
        "asserts nothing"
    ));
}

#[test]
fn removed_tests_count_production_overloads_reached_through_a_helper() {
    let mut before = chain(2, true);
    let tests = before.tests.get_mut(&LanguageId::python()).unwrap();
    call(tests.last_mut().unwrap(), "pay", "old.py", "pay");
    before
        .functions
        .push(declaration("old.py", "pay", "(x:int)", 0));
    let mut after = before.clone();
    after
        .tests
        .get_mut(&LanguageId::python())
        .unwrap()
        .remove(0);
    assert!(reports(before.clone(), &after, &[], "removed"));
    *after.functions.last_mut().unwrap() = declaration("old.py", "pay", "(x:str)", 0);
    assert!(!reports(before, &after, &[], "removed"));
}

#[test]
fn one_missing_call_keeps_the_other_occurrence_of_the_same_name_exact() {
    let before = helpers(true, &["a.py", "b.py"]);
    let mut after = helpers(false, &["a.py", "b.py"]);
    let tests = after.tests.get_mut(&LanguageId::python()).unwrap();
    tests[0].call_sites[1].target = None;
    let policies = policies();
    let gaps = crate::rules::unpaired_calls(&before, &after, &Default::default(), &policies);
    assert_eq!(
        gaps,
        [vec![Site::new(Path::new("case.py"), 40..45)], vec![]]
    );
    assert!(reports(before, &after, &[], "asserts nothing"));
}

#[test]
fn an_unresolved_sibling_can_still_find_a_helper_by_name() {
    let mut before = helpers(true, &["a.py", "b.py"]);
    let mut after = helpers(false, &["a.py", "b.py"]);
    for graph in [&mut before, &mut after] {
        let root = &mut graph.tests.get_mut(&LanguageId::python()).unwrap()[0];
        root.calls = vec!["verify".into()];
        for call in &mut root.call_sites {
            call.name = "verify".into();
        }
        root.call_sites[1].target = None;
    }
    assert!(!reports(before, &after, &[], "asserts nothing"));
}
