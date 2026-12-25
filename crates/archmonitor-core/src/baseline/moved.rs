//! Functions whose scope has another name now, such as those of a renamed class.

use super::accepted::AcceptedFindings;
use super::records::Records;
use super::FindingKey;
use crate::report::Finding;
use std::collections::BTreeMap;

impl AcceptedFindings<'_> {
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
            if records.left() > 0 && groups.contains_key(&group) {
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

fn with_scope(key: &FindingKey, scope: Option<String>) -> FindingKey {
    FindingKey {
        scope,
        ..key.clone()
    }
}

fn innermost(key: &FindingKey) -> Option<String> {
    let scope = key.scope.as_deref()?;
    scope.rsplit('.').next().map(str::to_string)
}
