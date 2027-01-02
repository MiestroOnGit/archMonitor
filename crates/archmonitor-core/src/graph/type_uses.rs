use super::ArchGraph;
use archmonitor_plugin_api::{LanguageFacts, LinkUse, Site, SourceLinks, TypeId, TypeTarget};
use archmonitor_plugin_api::{LanguageId, PackageId, TypeFact, TypeKind};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct GraphType {
    pub id: TypeId,
    pub name: String,
    pub qualified_name: String,
    pub package_id: PackageId,
    pub language: LanguageId,
    pub file: PathBuf,
    pub line: u32,
    pub kind: TypeKind,
    pub parent_type: Option<TypeId>,
    pub is_contract: bool,
    pub is_concrete: bool,
    pub is_nested: bool,
    pub nested_in_function: bool,
    pub is_static_nested: bool,
}

pub(super) fn graph_type(item: &LanguageFacts, ty: &TypeFact) -> GraphType {
    GraphType {
        id: ty.id.clone(),
        name: ty.name.clone(),
        qualified_name: ty.qualified_name.clone(),
        package_id: ty.package_id.clone(),
        language: item.language.clone(),
        file: ty.file.clone(),
        line: ty.line,
        kind: ty.kind,
        parent_type: ty.parent_type.clone(),
        is_contract: ty.is_contract,
        is_concrete: ty.is_concrete,
        is_nested: ty.is_nested,
        nested_in_function: ty.nested_in_function,
        is_static_nested: ty.is_static_nested,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TypeEdge {
    pub owner: TypeId,
    pub target: TypeId,
    pub file: PathBuf,
    pub line: u32,
    pub type_only: bool,
    pub accepted: bool,
}

pub(super) fn resolve(
    graph: &mut ArchGraph,
    facts: &[LanguageFacts],
    links: Option<&dyn SourceLinks>,
) {
    graph.kotlin_internal = internal_names(facts);
    let mut jvm = Jvm::default();
    for ty in graph
        .types
        .values()
        .filter(|t| matches!(t.language.as_str(), "java" | "kotlin"))
    {
        jvm.named
            .entry(&ty.qualified_name)
            .or_default()
            .push(&ty.id);
    }
    for item in facts {
        jvm.declarations.extend(&item.sites.declarations);
    }
    for reference in facts.iter().flat_map(|f| &f.type_uses) {
        let target = match &reference.target {
            TypeTarget::Resolved(id) => Ok(id),
            TypeTarget::Ambiguous => Err(()),
            TypeTarget::Jvm { names, stars, site } => {
                let Some(result) = jvm.target(names, stars, site.as_ref(), links) else {
                    continue;
                };
                result
            }
        };
        let Ok(target) = target else {
            graph
                .ambiguous_type_uses
                .insert((reference.file.clone(), reference.line));
            continue;
        };
        if target == &reference.owner || !graph.types.contains_key(target) {
            continue;
        }
        graph.type_uses.push(TypeEdge {
            owner: reference.owner.clone(),
            target: target.clone(),
            file: reference.file.clone(),
            line: reference.line,
            type_only: reference.type_only,
            accepted: false,
        });
    }
    graph.type_uses.sort_by(|a, b| {
        (&a.file, a.line, &a.owner, &a.target).cmp(&(&b.file, b.line, &b.owner, &b.target))
    });
}

#[derive(Default)]
struct Jvm<'a> {
    named: HashMap<&'a str, Vec<&'a TypeId>>,
    declarations: HashMap<&'a Site, &'a TypeId>,
}

impl<'a> Jvm<'a> {
    // No match is normal for a library type. Several declarations at the
    // winning precedence need an exact index link to one of those declarations.
    fn target(
        &self,
        names: &[String],
        stars: &[String],
        site: Option<&Site>,
        links: Option<&dyn SourceLinks>,
    ) -> Option<Result<&'a TypeId, ()>> {
        let first = names
            .iter()
            .find(|name| self.named.contains_key(name.as_str()))?;
        let choices: Vec<_> = if stars.contains(first) {
            stars
                .iter()
                .filter_map(|n| self.named.get(n.as_str()))
                .flatten()
                .copied()
                .collect()
        } else {
            self.named[first.as_str()].clone()
        };
        if let [ty] = choices.as_slice() {
            return Some(Ok(ty));
        }
        let indexed = site.and_then(|token| links?.reference(token, LinkUse::TypeReference, true));
        let found = indexed
            .as_ref()
            .and_then(|site| self.declarations.get(site).copied());
        Some(found.filter(|ty| choices.contains(ty)).ok_or(()))
    }
}

// A public overload or a public copy in another source tree makes a bare
// import insufficient evidence of an internal dependency.
fn internal_names(
    facts: &[LanguageFacts],
) -> std::collections::BTreeMap<String, archmonitor_plugin_api::VisibilityFact> {
    let mut declarations = std::collections::BTreeMap::new();
    for item in facts
        .iter()
        .filter(|item| item.language.as_str() == "kotlin")
    {
        for symbol in &item.visibility {
            let found = declarations
                .entry(symbol.qualified_name.clone())
                .or_insert_with(|| symbol.clone());
            found.internal &= symbol.internal;
        }
    }
    declarations.retain(|_, symbol| symbol.internal);
    declarations
}
