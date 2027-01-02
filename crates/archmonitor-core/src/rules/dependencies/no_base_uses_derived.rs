//! A class can have a single base class, even when several interfaces and
//! partial declarations appear in the same inheritance graph.
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::{Finding, RelatedLocation};
use crate::rules::{
    support::{finding, language_path_rule},
    test_code::is_test_file_at,
    Rule,
};
use archmonitor_plugin_api::{ImplementationFact, TypeId, TypeKind};
use std::collections::{HashMap, HashSet};

pub struct NoBaseUsesDerived;

impl Rule for NoBaseUsesDerived {
    fn id(&self) -> &'static str {
        "no_base_uses_derived"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let bases = base_classes(graph);
        let mut findings = vec![];
        let mut seen = HashSet::new();
        for edge in &graph.type_uses {
            let Some(owner) = graph.types.get(&edge.owner) else {
                continue;
            };
            if owner.language.as_str() != "csharp" {
                continue;
            }
            let Some(rule) = language_path_rule(policies, &owner.language, &edge.file, self.id())
            else {
                continue;
            };
            let target = &graph.types[&edge.target];
            if is_test_file_at(policies, &owner.language, &edge.file)
                || is_test_file_at(policies, &target.language, &target.file)
                || !seen.insert((&edge.file, edge.line, &edge.owner, &edge.target))
            {
                continue;
            }
            let Some(chain) = inheritance(graph, &bases, &edge.target, &edge.owner) else {
                continue;
            };
            let mut item = finding(
                self.id(),
                rule.severity,
                format!(
                    "base class {} uses its descendant {}",
                    owner.qualified_name, target.qualified_name
                ),
                Some(edge.file.clone()),
                Some(edge.line),
                None,
                Some(owner.qualified_name.clone()),
            );
            item.related = chain;
            findings.push(item);
        }
        findings
    }
}

type Bases<'a> = HashMap<&'a TypeId, Option<&'a ImplementationFact>>;

fn base_classes(graph: &ArchGraph) -> Bases<'_> {
    let mut bases = Bases::new();
    let is_class = |id| {
        graph.types.get(id).is_some_and(|ty| {
            ty.language.as_str() == "csharp"
                && matches!(ty.kind, TypeKind::Class | TypeKind::AbstractClass)
        })
    };
    for base in &graph.implementations {
        if !is_class(&base.implementor)
            || !is_class(&base.contract)
            || graph
                .ambiguous_type_uses
                .contains(&(base.file.clone(), base.line))
        {
            continue;
        }
        let known = bases.entry(&base.implementor).or_insert(Some(base));
        if known.is_some_and(|other| other.contract != base.contract) {
            *known = None;
        }
    }
    bases
}

fn inheritance(
    graph: &ArchGraph,
    bases: &Bases<'_>,
    descendant: &TypeId,
    ancestor: &TypeId,
) -> Option<Vec<RelatedLocation>> {
    let mut current = descendant;
    let mut chain = vec![];
    let mut visited = HashSet::new();
    while current != ancestor {
        if !visited.insert(current) {
            return None;
        }
        let base = bases.get(current).copied().flatten()?;
        chain.push(RelatedLocation {
            file: base.file.clone(),
            line: Some(base.line),
            message: format!(
                "{} extends {}",
                graph.types[current].qualified_name, graph.types[&base.contract].qualified_name
            ),
        });
        current = &base.contract;
    }
    Some(chain)
}
