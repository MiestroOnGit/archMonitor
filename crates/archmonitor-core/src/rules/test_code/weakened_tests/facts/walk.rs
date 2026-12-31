//! Only name guesses need a depth limit. Exact helper calls can cross any
//! number of files, including cycles and files that moved between revisions.
use super::{Links, Test};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

const MOST_STEPS: usize = 6;
const MOST_PLACES: usize = 3;

/// Find the tests affected by a changed, moved or deleted helper.
pub(super) fn include_callers<'a>(
    changed: &mut HashSet<&'a Path>,
    old: &BTreeMap<&'a Path, Vec<Test<'a>>>,
    left: &Links<'a>,
    new: &BTreeMap<&'a Path, Vec<Test<'a>>>,
    right: &Links<'a>,
    place: impl Fn(&'a Path) -> &'a Path,
) {
    let mut callers: HashMap<&Path, Vec<&Path>> = HashMap::new();
    let mut collect = |files: &BTreeMap<&'a Path, Vec<Test<'a>>>,
                       links: &Links<'a>,
                       mapped: &dyn Fn(&'a Path) -> &'a Path| {
        for (&file, tests) in files {
            let calls = tests.iter().flat_map(|(_, test)| links.get(test));
            for (_, helper) in calls.filter_map(|call| call.helper) {
                callers.entry(mapped(&helper.file)).or_default().push(file);
            }
        }
    };
    collect(old, left, &place);
    collect(new, right, &|file| file);
    let mut queue: Vec<_> = changed.iter().copied().collect();
    while let Some(file) = queue.pop() {
        if let Some(incoming) = callers.remove(file) {
            queue.extend(incoming.into_iter().filter(|path| changed.insert(path)));
        }
    }
}

/// Collect unchanged helper bodies for the selected tests. Exhaust direct
/// links before taking each step through a guessed spelling.
pub(super) fn helpers<'a>(
    tests: &[Test<'a>],
    mut names: HashSet<&'a str>,
    links: &Links<'a>,
    roots: &[Test<'a>],
) -> Vec<Test<'a>> {
    let mut by_name: HashMap<&str, Vec<Test<'a>>> = HashMap::new();
    let mut available = HashSet::new();
    for &(lang, test) in tests {
        by_name.entry(&test.name).or_default().push((lang, test));
        if !test.is_test {
            available.insert(std::ptr::from_ref(test));
        }
    }
    let mut found = Vec::new();
    let mut todo = roots.to_vec();
    for depth in 0..=MOST_STEPS {
        while let Some((_, test)) = todo.pop() {
            names.extend(test.calls.iter().map(String::as_str));
            let targets = links.get(test).iter().filter_map(|call| call.helper);
            let new = targets.filter(|(_, test)| available.remove(&std::ptr::from_ref(*test)));
            for helper in new {
                found.push(helper);
                todo.push(helper);
            }
        }
        if depth == MOST_STEPS {
            break;
        }
        let candidates = names.drain().filter_map(|name| by_name.remove(name));
        let candidates = candidates.filter(|places| places.len() <= MOST_PLACES);
        for helper in candidates.flatten() {
            if available.remove(&std::ptr::from_ref(helper.1)) {
                found.push(helper);
                todo.push(helper);
            }
        }
        if todo.is_empty() {
            break;
        }
    }
    found.sort_by_key(|(_, test)| (&test.file, test.line, &test.name));
    found
}
