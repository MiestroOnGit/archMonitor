//! Record the outcome of a frontend question once, including any rejection
//! after the language checks an otherwise valid SCIP answer.
use crate::scip::BoundScip;
use crate::PolicyIndex;
use archmonitor_plugin_api::{Site, SourceFile, SourceLinks};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

mod pairs;
use archmonitor_plugin_api::{Candidates, LinkQuestion, LinkRequest, LinkUse as Kind};
pub(super) use pairs::PairPlan;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Decisions {
    queries: Mutex<HashMap<Key, Decision>>,
    aliases: Mutex<HashMap<Site, Site>>,
    type_only: Mutex<HashSet<Site>>,
    blocked: HashSet<Key>,
}

#[derive(Clone, Eq, PartialEq, Hash)]
struct Key {
    origin: Site,
    site: Site,
    kind: Kind,
    question: LinkQuestion,
}

impl From<LinkRequest<'_>> for Key {
    fn from(q: LinkRequest<'_>) -> Self {
        Self {
            origin: q.origin.clone(),
            site: q.token.clone(),
            kind: q.consumer,
            question: q.question,
        }
    }
}

trait Policy {
    fn name(self) -> &'static str;
    fn active(self, policies: &PolicyIndex, file: &SourceFile, type_only: bool) -> bool;
}

impl Policy for Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Alias => "import aliases",
            Self::Usage => "uses",
            Self::Import => "imports",
            Self::Test => "test calls",
            Self::Type => "types",
            Self::TypeReference => "type references",
            Self::Injection => "injections",
            Self::Implementation => "implementations",
        }
    }

    fn active(self, policies: &PolicyIndex, file: &SourceFile, type_only: bool) -> bool {
        let policy = policies.for_language_path(&file.language, &file.relative_path);
        let active = |id: &str| {
            policy.rule(id).is_some_and(|r| {
                r.enabled
                    && !(type_only
                        && matches!(id, "no_package_cycles" | "no_file_cycles")
                        && r.params.skip_type_imports)
                    && !crate::rules::path_excluded(&file.relative_path, &r.params.exclude)
            })
        };
        match self {
            Self::Import => crate::config::IMPORT_RULES.iter().any(|id| active(id)),
            Self::Type | Self::Implementation => active("min_interface_implementations"),
            Self::TypeReference => active("no_type_cycles") || active("no_base_uses_derived"),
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
    fn kind(&self) -> Kind {
        if self.usage_only {
            Kind::Alias
        } else {
            Kind::Type
        }
    }

    pub(super) fn record(&self, request: LinkRequest<'_>, found: bool) -> bool {
        let key = Key::from(request);
        let blocked = self.decisions.blocked.contains(&key);
        let reason = if blocked {
            Some("missing comparison evidence")
        } else if !found
            && request.origin != request.token
            && matches!(request.consumer, Kind::Type | Kind::Injection)
        {
            Some("unresolved alias")
        } else if !found {
            Some(self.bound.declined(request.token))
        } else {
            None
        };
        let mut all = self.decisions.queries.lock().unwrap();
        let decision = all.entry(key).or_insert(Decision {
            local: request.local,
            reason,
        });
        decision.local |= request.local || (blocked && found && request.consumer == Kind::Test);
        !blocked
    }

    fn verify_aliases(&self, req: LinkRequest<'_>, target: &Site) -> bool {
        let aliases = self.decisions.aliases.lock().unwrap();
        let mut seen = HashSet::new();
        let mut current = target.clone();
        while let Some(next) = aliases.get(&current) {
            if !seen.insert(next) {
                self.finish(req, false);
                return false;
            }
            let hop = LinkRequest { token: next, ..req };
            let answer = self.bound.probe(hop);
            if !self.record(hop, !answer.sites.is_empty()) {
                return false;
            }
            let Some(site) = answer.unique() else { break };
            current = site;
        }
        true
    }
}

impl SourceLinks for Traced<'_, '_> {
    fn probe(&self, req: LinkRequest<'_>) -> Candidates {
        let mut result = self.bound.probe(req);
        if req.consumer == Kind::Test && !self.paired {
            result.sites.clear();
        }
        let found = result.module.is_some() || !result.sites.is_empty();
        if !self.record(req, found) {
            return Candidates::default();
        }
        if req.local
            && matches!(
                req.question,
                LinkQuestion::Definition | LinkQuestion::Declarations
            )
            && result.sites.len() == 1
            && result
                .sites
                .first()
                .is_some_and(|s| !self.verify_aliases(req, s))
        {
            self.finish(req, false);
            return Candidates::default();
        }
        result
    }
    fn finish(&self, request: LinkRequest<'_>, accepted: bool) {
        let mut all = self.decisions.queries.lock().unwrap();
        if let Some(d) = all.get_mut(&request.into()) {
            d.local |= request.local;
            if !accepted {
                d.reason.get_or_insert("rejected by frontend");
            }
        }
    }
    fn definition(&self, site: &Site) -> Option<Site> {
        self.reference(site, self.kind(), false)
    }
    fn local_alias(&self, declaration: &Site, target: &Site) {
        self.decisions
            .aliases
            .lock()
            .unwrap()
            .insert(declaration.clone(), target.clone());
    }
    fn test_target(&self, site: &Site, local: bool) -> Option<Site> {
        self.reference(site, Kind::Test, local)
    }
    fn project_definition(&self, site: &Site) -> Option<Site> {
        self.reference(site, self.kind(), true)
    }
    fn project_data(&self, site: &Site) -> Option<Site> {
        self.reference(site, Kind::Injection, true)
    }
    fn declarations(&self, site: &Site) -> Vec<Site> {
        self.parts(site, Kind::Import, false)
    }
    fn project_declarations(&self, site: &Site) -> Vec<Site> {
        self.parts(site, Kind::Import, true)
    }
    fn type_only_import(&self, site: &Site) {
        self.decisions
            .type_only
            .lock()
            .unwrap()
            .insert(site.clone());
    }
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.probe(LinkRequest::new(
            site,
            Kind::Import,
            LinkQuestion::Module,
            false,
        ))
        .module
    }
    fn project_module(&self, site: &Site) -> Option<PathBuf> {
        self.probe(LinkRequest::new(
            site,
            Kind::Import,
            LinkQuestion::Module,
            true,
        ))
        .module
    }
    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.probe(LinkRequest::new(
            site,
            Kind::Implementation,
            LinkQuestion::Implementations,
            false,
        ))
        .sites
    }
    fn rejected(&self, site: &Site) {
        // Older frontends supply just the site. Resolve a rejection only when unambiguous.
        let mut queries = self.decisions.queries.lock().unwrap();
        let mut at = queries
            .iter_mut()
            .filter(|(key, _)| &key.site == site && key.origin == key.site);
        if let Some((_, d)) = at.next().filter(|_| at.next().is_none()) {
            d.reason.get_or_insert("rejected by frontend");
        }
    }
}

mod report;
