//! Record the outcome of a frontend question once, including any rejection
//! after the language checks an otherwise valid SCIP answer.
use super::FacadeError;
use crate::scip::BoundScip;
use crate::{LoadedConfig, PolicyIndex};
use archmonitor_plugin_api::{slash_path, Site, SourceFile, SourceLinks};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct Decisions {
    queries: Mutex<HashMap<(Site, Kind), Decision>>,
    aliases: Mutex<HashMap<Site, Site>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Kind {
    Import,
    Type,
    Injection,
    Implementation,
    Test,
    Alias,
    Usage,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Alias => "import aliases",
            Self::Usage => "ambiguous uses",
            Self::Import => "imports",
            Self::Test => "test calls",
            Self::Type => "types",
            Self::Injection => "injections",
            Self::Implementation => "implementations",
        }
    }

    fn active(self, policies: &PolicyIndex, file: &SourceFile) -> bool {
        let policy = policies.for_language_path(&file.language, &file.relative_path);
        let active = |id: &str| {
            policy.rule(id).is_some_and(|r| {
                r.enabled && !crate::rules::path_excluded(&file.relative_path, &r.params.exclude)
            })
        };
        match self {
            Self::Import => crate::config::IMPORT_RULES.iter().any(|id| active(id)),
            Self::Type | Self::Implementation => active("min_interface_implementations"),
            Self::Usage | Self::Alias => active("no_unused_code"),
            Self::Test => active("weakened_tests"),
            Self::Injection => active("max_injected_dependencies"),
        }
    }
}

struct Decision {
    local: bool,
    reason: Option<&'static str>,
}

pub(super) struct Traced<'a, 'data> {
    pub(super) bound: &'a BoundScip<'data>,
    pub(super) paired: bool,
    pub(super) usage_only: bool,
    pub(super) decisions: &'a Decisions,
}

impl Traced<'_, '_> {
    pub(super) fn usage(&self, site: &Site, local: bool, found: bool) {
        self.record(site, Kind::Usage, local, found);
    }

    fn project_target(&self, site: &Site, kind: Kind) -> Option<Site> {
        let answer = self.bound.definition(site);
        self.record(site, kind, true, answer.is_some());
        let aliases = self.decisions.aliases.lock().unwrap();
        let mut seen = std::collections::HashSet::new();
        let mut current = answer.clone();
        while let Some(next) = current.as_ref().and_then(|s| aliases.get(s)) {
            if !seen.insert(next) {
                self.rejected(next);
                break;
            }
            current = self.bound.definition(next);
            self.record(next, kind, true, current.is_some());
        }
        answer
    }

    fn record(&self, site: &Site, kind: Kind, local: bool, found: bool) {
        let reason = (!found).then(|| self.bound.declined(site));
        let mut all = self.decisions.queries.lock().unwrap();
        let decision = all
            .entry((site.clone(), kind))
            .or_insert(Decision { local, reason });
        decision.local |= local;
    }
}

impl SourceLinks for Traced<'_, '_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        let result = self.bound.definition(site);
        let kind = if self.usage_only {
            Kind::Alias
        } else {
            Kind::Type
        };
        self.record(site, kind, false, result.is_some());
        result
    }
    fn local_alias(&self, declaration: &Site, target: &Site) {
        self.decisions
            .aliases
            .lock()
            .unwrap()
            .insert(declaration.clone(), target.clone());
    }
    fn test_target(&self, site: &Site, local: bool) -> Option<Site> {
        let result = self.bound.definition(site).filter(|_| self.paired);
        self.record(site, Kind::Test, local, result.is_some());
        result
    }
    fn project_definition(&self, site: &Site) -> Option<Site> {
        let kind = if self.usage_only {
            Kind::Alias
        } else {
            Kind::Type
        };
        self.project_target(site, kind)
    }
    fn project_data(&self, site: &Site) -> Option<Site> {
        self.project_target(site, Kind::Injection)
    }
    fn declarations(&self, site: &Site) -> Vec<Site> {
        let result = self.bound.declarations(site);
        self.record(site, Kind::Import, false, !result.is_empty());
        result
    }
    fn project_declarations(&self, site: &Site) -> Vec<Site> {
        let result = self.bound.declarations(site);
        self.record(site, Kind::Import, true, !result.is_empty());
        result
    }
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        let result = self.bound.module_file(site);
        self.record(site, Kind::Import, false, result.is_some());
        result
    }
    fn project_module(&self, site: &Site) -> Option<PathBuf> {
        let result = self.bound.module_file(site);
        self.record(site, Kind::Import, true, result.is_some());
        result
    }
    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        let result = self.bound.implementation_targets(site);
        self.record(site, Kind::Implementation, false, !result.is_empty());
        result
    }
    fn rejected(&self, site: &Site) {
        let mut all = self.decisions.queries.lock().unwrap();
        for kind in [
            Kind::Import,
            Kind::Type,
            Kind::Injection,
            Kind::Test,
            Kind::Alias,
        ] {
            if let Some(answer) = all.get_mut(&(site.clone(), kind)) {
                answer.reason = Some("rejected by frontend");
            }
        }
    }
}

#[derive(Default)]
struct Summary {
    asked: usize,
    resolved: usize,
    missing: BTreeMap<&'static str, (usize, String)>,
}

impl Decisions {
    /// A current index alone can prove a test calls a project function. It
    /// cannot say which function the other revision called.
    pub(super) fn require_test_pairs(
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
        for ((site, kind), decision) in self.queries.lock().unwrap().iter_mut() {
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

    pub(super) fn report(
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
        let mut all: Vec<_> = self.queries.into_inner().unwrap().into_iter().collect();
        all.sort_by(|((a, _), _), ((b, _), _)| {
            (&a.file, a.bytes.start, a.bytes.end).cmp(&(&b.file, b.bytes.start, b.bytes.end))
        });
        for ((site, kind), answer) in all {
            let Some(file) = by_path.get(&site.file) else {
                continue;
            };
            if !kind.active(&policies, file) {
                continue;
            }
            let summary: &mut Summary = summaries.entry((&file.language, kind.name())).or_default();
            summary.asked += 1;
            let Some(reason) = answer.reason else {
                summary.resolved += 1;
                continue;
            };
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
            notes.push(message);
        }
        if notes.is_empty() {
            notes.push(format!("SCIP {side}: no eligible lookups"));
        }
        Ok(notes)
    }
}
