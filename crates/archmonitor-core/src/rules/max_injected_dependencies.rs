use super::support::{finding, language_path_rule, resolved_max, type_rule};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use archmonitor_plugin_api::{InjectionSite, TypeId};
use std::collections::BTreeMap;

pub struct MaxInjectedDependencies;

impl Rule for MaxInjectedDependencies {
    fn id(&self) -> &'static str {
        "max_injected_dependencies"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut by_type: BTreeMap<TypeId, Vec<&archmonitor_plugin_api::InjectionFact>> =
            BTreeMap::new();
        for injection in &graph.injections {
            by_type
                .entry(injection.type_id.clone())
                .or_default()
                .push(injection);
        }

        let mut findings = Vec::new();
        for (type_id, sites) in by_type {
            let ty = graph.types.get(&type_id);
            let rule = if let Some(ty) = ty {
                type_rule(policies, ty, self.id())
            } else {
                let first = sites[0];
                let language = graph
                    .packages
                    .values()
                    .find(|package| package.files.iter().any(|file| file == &first.file))
                    .map(|package| package.language.clone())
                    .unwrap_or_else(|| LanguageIdFallback::from_type_id(&type_id));
                language_path_rule(policies, &language, &first.file, self.id())
            };
            let Some(rule) = rule else {
                continue;
            };
            if let Some(finding) = evaluate_type(self.id(), &rule, graph, ty, &sites) {
                findings.push(finding);
            }
        }
        findings
    }
}

struct LanguageIdFallback;

impl LanguageIdFallback {
    fn from_type_id(type_id: &TypeId) -> archmonitor_plugin_api::LanguageId {
        let language = type_id.as_str().split(':').next().unwrap_or("").to_string();
        archmonitor_plugin_api::LanguageId::new(language)
    }
}

fn evaluate_type(
    rule_id: &str,
    rule: &ResolvedRule,
    graph: &ArchGraph,
    ty: Option<&crate::graph::GraphType>,
    sites: &[&archmonitor_plugin_api::InjectionFact],
) -> Option<Finding> {
    let max = resolved_max(&rule.params, 8);
    let field_count: u32 = sites
        .iter()
        .filter(|site| site.site == InjectionSite::Field)
        .map(|site| site.collaborator_count)
        .sum();
    let callable_sites: Vec<_> = sites
        .iter()
        .copied()
        .filter(|site| site.site != InjectionSite::Field)
        .collect();

    let worst = if callable_sites.is_empty() {
        field_budget_violation(sites, field_count, max)
    } else {
        callable_budget_violation(&callable_sites, field_count, max)
    };

    let (total, site) = worst?;
    let type_name = ty
        .map(|ty| ty.qualified_name.clone())
        .unwrap_or_else(|| site.type_id.as_str().to_string());
    let package = ty.and_then(|ty| {
        graph
            .packages
            .get(&ty.package_id)
            .map(|package| package.name.clone())
    });
    let found = finding(
        rule_id,
        rule.severity,
        format!("type {type_name} injects {total} collaborator(s) at one budget; maximum is {max}"),
        Some(site.file.clone()),
        Some(site.line),
        package,
        Some(type_name),
    );
    Some(found.measured(u64::from(total), max))
}

fn field_budget_violation<'a>(
    sites: &[&'a archmonitor_plugin_api::InjectionFact],
    field_count: u32,
    max: u64,
) -> Option<(u32, &'a archmonitor_plugin_api::InjectionFact)> {
    if field_count as u64 <= max {
        return None;
    }
    sites
        .iter()
        .copied()
        .find(|site| site.site == InjectionSite::Field)
        .map(|site| (field_count, site))
}

fn callable_budget_violation<'a>(
    callable_sites: &[&'a archmonitor_plugin_api::InjectionFact],
    field_count: u32,
    max: u64,
) -> Option<(u32, &'a archmonitor_plugin_api::InjectionFact)> {
    let mut worst: Option<(u32, &archmonitor_plugin_api::InjectionFact)> = None;
    for site in callable_sites {
        let total = site.collaborator_count + field_count;
        if total as u64 <= max {
            continue;
        }
        worst = worse_injection(worst, total, site);
    }
    worst
}

fn worse_injection<'a>(
    worst: Option<(u32, &'a archmonitor_plugin_api::InjectionFact)>,
    total: u32,
    site: &'a archmonitor_plugin_api::InjectionFact,
) -> Option<(u32, &'a archmonitor_plugin_api::InjectionFact)> {
    match worst {
        Some((current, current_site)) if current >= total => Some((current, current_site)),
        _ => Some((total, site)),
    }
}
