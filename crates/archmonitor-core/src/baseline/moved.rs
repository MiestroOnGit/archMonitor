//! Functions whose scope has another name now, such as those of a renamed class.

use super::accepted::AcceptedFindings;
use super::records::Records;
use super::FindingKey;
use crate::graph::FunctionNames;
use crate::report::Finding;
use std::collections::BTreeMap;

impl AcceptedFindings<'_> {
    /// Keep the records of functions that are still there without a finding. `found` counts
    /// the findings with a key.
    pub(super) fn keep_improved(&mut self, found: impl Fn(&FindingKey) -> usize) {
        let functions = self.functions;
        let records = self.remaining.iter();
        let improved = records.filter(|(key, records)| {
            let without_finding = functions_of(functions, key).saturating_sub(found(key));
            records.left() > 0 && records.left() <= without_finding
        });
        self.improved = improved.map(|(key, _)| *key).collect();
    }

    /// Accept functions by the records that no function has any more. One whose
    /// innermost scope kept its name comes first, and has to be within that record. An
    /// older baseline does not name scopes at all.
    pub(super) fn accept_moved(
        &mut self,
        unknown: &[(&FindingKey, usize)],
        findings: &mut [Finding],
        accepted: &mut [bool],
    ) {
        let worse = self.accept_by_scope(innermost, unknown, findings, accepted);
        let mut unknown = unknown.to_vec();
        unknown.retain(|(_, index)| !accepted[*index] && !worse.contains(index));
        self.accept_by_scope(|_| None, &unknown, findings, accepted);
    }

    /// Returns the findings that got worse than a record for the same innermost scope.
    fn accept_by_scope(
        &mut self,
        scope: fn(&FindingKey) -> Option<String>,
        unknown: &[(&FindingKey, usize)],
        findings: &mut [Finding],
        accepted: &mut [bool],
    ) -> Vec<usize> {
        let mut named = Vec::new();
        let mut groups: BTreeMap<FindingKey, Vec<usize>> = BTreeMap::new();
        for (key, index) in unknown {
            let group = with_scope(key, scope(key));
            groups.entry(group).or_default().push(*index);
        }
        let mut left = self.take_left(&groups, scope);
        for (group, records) in &mut left {
            let mut worse = self.accept_by(records, &groups[group], findings, accepted);
            // Without a common name, the records are not about these functions.
            worse.retain(|_| group.scope.is_some());
            named.extend(self.name_recorded(records, &worse, findings));
        }
        self.put_back(left, scope);
        named
    }

    /// Take the records that are left for each of the groups.
    fn take_left(
        &mut self,
        groups: &BTreeMap<FindingKey, Vec<usize>>,
        scope: fn(&FindingKey) -> Option<String>,
    ) -> BTreeMap<FindingKey, Records> {
        let mut left: BTreeMap<FindingKey, Records> = BTreeMap::new();
        for (key, records) in &mut self.remaining {
            let group = with_scope(key, scope(key));
            let is_free = records.left() > 0 && !self.improved.contains(key);
            if is_free && groups.contains_key(&group) {
                left.entry(group).or_default().absorb(records);
            }
        }
        left
    }

    /// Give back what nothing used. Any of the scopes can have it.
    fn put_back(
        &mut self,
        mut left: BTreeMap<FindingKey, Records>,
        scope: fn(&FindingKey) -> Option<String>,
    ) {
        for (key, records) in &mut self.remaining {
            if let Some(mut unused) = left.remove(&with_scope(key, scope(key))) {
                records.absorb(&mut unused);
            }
        }
    }
}

/// How many functions there are with the name and the scope in `key`.
fn functions_of(functions: &FunctionNames, key: &FindingKey) -> usize {
    let (Some(file), Some(scope)) = (&key.file, &key.scope) else {
        return 0;
    };
    let Some(text) = key.message.strip_prefix("function ") else {
        return 0;
    };
    // The message goes on with ` has 20 line(s)` or ` nests 5 level(s)`. A Kotlin name in
    // backticks can hold these words, too.
    let ends = [" has ", " nests "].into_iter();
    let name = ends
        .filter_map(|end| Some(text.rsplit_once(end)?.0))
        .max_by_key(|it| it.len());
    name.map_or(0, |name| functions.count(file, scope, name))
}

fn with_scope(key: &FindingKey, scope: Option<String>) -> FindingKey {
    FindingKey {
        scope,
        ..key.clone()
    }
}

fn innermost(key: &FindingKey) -> Option<String> {
    key.scope.as_deref().map(last_name).map(str::to_string)
}

/// `it(reads a.json)` of `describe(shop).it(reads a.json)`: a dot in brackets belongs to
/// the name. `IA.` of `Shop.IA.`, as C# writes the interface of a method.
fn last_name(scope: &str) -> &str {
    let names = scope.trim_end_matches('.');
    let mut depth = 0_usize;
    let mut start = 0;
    let mut before = ' ';
    for (index, ch) in names.char_indices() {
        match ch {
            '(' | '<' => depth += 1,
            // The arrow of a function type closes nothing.
            '>' if before == '-' => {}
            ')' | '>' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => start = index + 1,
            _ => {}
        }
        before = ch;
    }
    &scope[start..]
}

#[cfg(test)]
mod tests {
    use super::last_name;

    #[test]
    fn a_dot_in_brackets_belongs_to_the_name() {
        for (scope, name) in [
            ("add", "add"),
            ("a.Shop", "Shop"),
            ("A.Shop.IA.", "IA."),
            ("describe(v1.0).it(reads a.json)", "it(reads a.json)"),
            ("shop.app.get(/v1.0/users)", "get(/v1.0/users)"),
            ("shop.Map<a.Key,a.Value>", "Map<a.Key,a.Value>"),
            ("shop.List<()->a.Item>", "List<()->a.Item>"),
        ] {
            assert_eq!(last_name(scope), name);
        }
    }
}
