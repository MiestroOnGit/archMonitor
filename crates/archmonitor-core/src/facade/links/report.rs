use super::{Decision, Decisions, Key, Kind, LinkQuestion, Policy};
use crate::facade::FacadeError;
use crate::scip::BoundScip;
use crate::{LoadedConfig, PolicyIndex};
use archmonitor_plugin_api::{slash_path, Site, SourceFile, SourceLinks};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(Default)]
struct Summary {
    asked: usize,
    resolved: usize,
    advisory_missing: usize,
    missing: BTreeMap<&'static str, (usize, String)>,
}

impl Decisions {
    /// A current index alone can prove a test calls a project function. It
    /// cannot say which function the other revision called.
    pub(in crate::facade) fn require_test_pairs(
        &self,
        graph: &crate::ArchGraph,
        root: &std::path::Path,
        files: &[SourceFile],
        bound: &BoundScip<'_>,
        paired: bool,
    ) {
        if graph.tests.is_empty() || (paired && bound.scip.skipped.is_empty()) {
            return;
        }
        let full = BoundScip::bind(bound.scip, root, files, |_| true);
        let declarations: std::collections::HashSet<_> = graph
            .functions
            .iter()
            .filter_map(|f| {
                let (span, _) = f.declaration.as_ref()?;
                Some(Site::new(&f.file, span.clone()))
            })
            .collect();
        for (Key { site, kind, .. }, decision) in self.queries.lock().unwrap().iter_mut() {
            if *kind != Kind::Test || decision.reason.is_none() {
                continue;
            }
            if full
                .definition(site)
                .is_some_and(|target| declarations.contains(&target))
            {
                decision.local = true;
                decision.reason = Some("missing comparison evidence");
            }
        }
    }

    fn active(
        self,
        by_path: &HashMap<&PathBuf, &SourceFile>,
        policies: &PolicyIndex,
    ) -> Vec<((Site, Kind, LinkQuestion), Decision)> {
        let type_only = self.type_only.into_inner().unwrap();
        let mut unique = HashMap::<_, Decision>::new();
        for (key, d) in self.queries.into_inner().unwrap() {
            // A relationship is optional. Its absence matters only for pairing.
            if key.kind == Kind::Usage && key.question == LinkQuestion::Implementations {
                continue;
            }
            if by_path.get(&key.origin.file).is_some_and(|f| {
                key.kind
                    .active(policies, f, type_only.contains(&key.origin))
            }) {
                let entry = unique
                    .entry((key.site, key.kind, key.question))
                    .or_insert(Decision {
                        local: false,
                        reason: None,
                    });
                entry.local |= d.local;
                entry.reason = entry.reason.max(d.reason);
            }
        }
        let mut all: Vec<_> = unique.into_iter().collect();
        all.sort_by(|((a, k, q), _), ((b, l, r), _)| {
            (&a.file, a.bytes.start, a.bytes.end, k, q).cmp(&(
                &b.file,
                b.bytes.start,
                b.bytes.end,
                l,
                r,
            ))
        });
        all
    }

    pub(in crate::facade) fn report(
        self,
        files: &[SourceFile],
        config: &LoadedConfig,
        strict: bool,
        side: &str,
    ) -> Result<Vec<String>, FacadeError> {
        let policies = PolicyIndex::new(config.clone());
        let by_path: HashMap<_, _> = files.iter().map(|f| (&f.relative_path, f)).collect();
        let mut summaries = BTreeMap::new();
        let mut failures = Vec::new();
        let all = self.active(&by_path, &policies);
        for ((site, kind, _), answer) in all {
            let Some(file) = by_path.get(&site.file) else {
                continue;
            };
            let summary: &mut Summary = summaries.entry((&file.language, kind.name())).or_default();
            summary.asked += 1;
            let Some(reason) = answer.reason else {
                summary.resolved += 1;
                continue;
            };
            summary.advisory_missing += usize::from(!answer.local);
            let entry = summary.missing.entry(reason).or_default();
            entry.0 += 1;
            if entry.1.is_empty() {
                let line = file.contents.as_bytes()[..site.bytes.start.min(file.contents.len())]
                    .iter()
                    .filter(|b| **b == b'\n')
                    .count()
                    + 1;
                entry.1 = format!("{}:{line}", slash_path(&site.file));
            }
            if strict && answer.local {
                failures.push((site, kind, reason));
            }
        }

        if let Some((site, kind, reason)) = failures.first() {
            let file = by_path[&site.file];
            let line = file.contents.as_bytes()[..site.bytes.start.min(file.contents.len())]
                .iter()
                .filter(|b| **b == b'\n')
                .count()
                + 1;
            let first = format!(
                "{}:{line} ({} {}, {reason})",
                slash_path(&site.file),
                file.language,
                kind.name()
            );
            return Err(FacadeError::Message(format!("required SCIP links missing for {} project reference(s) in {side}, including {first}",failures.len())));
        }
        let mut notes = Vec::new();
        for ((language, kind), s) in summaries {
            let mut message = format!(
                "SCIP {side} {language} {kind}: {} requested, {} accepted",
                s.asked, s.resolved
            );
            for (reason, (count, location)) in s.missing {
                message.push_str(&format!(", {count} {reason} (e.g. {location})"));
            }
            if s.advisory_missing > 0 {
                message.push_str(&format!(", optional misses: {}", s.advisory_missing));
            }
            notes.push(message);
        }
        if notes.is_empty() {
            notes.push(format!("SCIP {side}: no eligible lookups"));
        }
        Ok(notes)
    }
}
