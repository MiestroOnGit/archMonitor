//! Which classes are abstract, and which classes implement them.

use crate::lookup::lookup_with;
use crate::pending::{ClassMeta, Pending, PendingBase};
use crate::syntax::{function_info, is_member_declaration, is_type_specifier, FunctionInfo};
use archmonitor_plugin_api::{
    ImplementationFact, LanguageFacts, Site, SourceLinks, TypeFact, TypeId, TypeKind,
};
use extract_common::keep_first_declarations;
use std::collections::{BTreeSet, HashMap, HashSet};
use tree_sitter::Node;

/// The methods that a class body declares, also inside `#if` and templates.
pub(crate) fn class_meta(body: Node<'_>, class_name: &str, source: &str) -> ClassMeta {
    let mut meta = ClassMeta::default();
    read_members(body, class_name, source, &mut meta);
    meta
}

fn read_members(node: Node<'_>, class_name: &str, source: &str, meta: &mut ClassMeta) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if is_type_specifier(child.kind()) {
            continue;
        }
        if !is_member_declaration(child) {
            read_members(child, class_name, source, meta);
            continue;
        }
        if let Some(info) = function_info(child, source) {
            add_member(info, class_name, meta);
        }
    }
}

fn add_member(info: FunctionInfo, class_name: &str, meta: &mut ClassMeta) {
    meta.has_pure_virtual |= info.pure_virtual;
    if info.is_destructor || info.name == class_name {
        return;
    }
    if info.pure_virtual {
        meta.pure_methods.insert(info.name);
        return;
    }
    // Only constructors, destructors, and conversions have no return type. What
    // else looks like that is a macro.
    let is_operator = info.name.starts_with("operator");
    meta.has_macro_members |= !info.has_return_type && !is_operator;
    meta.declared_methods.insert(info.name);
}

pub(crate) fn resolve_contracts(
    pending: &Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let implementations = implementations(pending, facts, links);
    let mut bases: HashMap<&TypeId, Vec<&TypeId>> = HashMap::new();
    for item in &implementations {
        let known = bases.entry(&item.implementor).or_default();
        known.push(&item.contract);
    }
    let hierarchy = Hierarchy {
        meta: &pending.class_meta,
        bases,
    };
    for ty in facts.types.iter_mut().filter(|ty| is_class_like(ty)) {
        let direct = hierarchy.meta.get(&ty.id).map(|meta| meta.has_pure_virtual);
        let is_abstract =
            direct.unwrap_or(ty.is_contract) || hierarchy.members(&ty.id).is_incomplete();
        ty.is_contract = is_abstract;
        ty.is_concrete = !is_abstract;
        if is_abstract {
            ty.kind = TypeKind::AbstractClass;
        }
    }
    facts.implementations.extend(implementations);
    keep_first_declarations(&mut facts.types);
}

fn is_class_like(ty: &TypeFact) -> bool {
    matches!(
        ty.kind,
        TypeKind::Class | TypeKind::Struct | TypeKind::AbstractClass
    )
}

fn implementations(
    pending: &Pending,
    facts: &LanguageFacts,
    links: Option<&dyn SourceLinks>,
) -> Vec<ImplementationFact> {
    let classes: HashMap<_, _> = facts
        .types
        .iter()
        .filter(|ty| links.is_some() && is_class_like(ty))
        .map(|ty| (&pending.declarations[&ty.id], &ty.id))
        .collect();
    let aliases: HashMap<_, _> = pending
        .aliases
        .iter()
        .map(|(name, rhs)| (name, rhs))
        .collect();
    let mut seen = HashSet::new();
    pending
        .bases
        .iter()
        .filter_map(|base| {
            let indexed = || indexed_base(links?, pending, &classes, &aliases, base);
            let contract = lookup_with(facts, &base.site.file, &base.base, indexed)?;
            if contract == base.implementor || !seen.insert((&base.implementor, contract.clone())) {
                return None;
            }
            Some(ImplementationFact {
                implementor: base.implementor.clone(),
                contract,
                file: base.site.file.clone(),
                line: base.line,
            })
        })
        .collect()
}

fn indexed_base(
    links: &dyn SourceLinks,
    pending: &Pending,
    classes: &HashMap<&Site, &TypeId>,
    aliases: &HashMap<&Site, &Site>,
    base: &PendingBase,
) -> Option<TypeId> {
    let class = pending.declarations.get(&base.implementor)?;
    classes.get(class)?;
    let mut name = &base.site;
    let mut visited = HashSet::new();
    while let Some(target) = links.definition(name) {
        if let Some(id) = classes.get(&target) {
            return Some((*id).clone());
        }
        let Some(rhs) = aliases.get(&target) else {
            break;
        };
        if !visited.insert(*rhs) {
            return None;
        }
        name = rhs;
    }
    // Through a using-alias the name leads to the alias. scip-clang also links
    // the class to its actual base. Never guess between several bases.
    if !base.only_base {
        return None;
    }
    let targets = links.implementation_targets(class);
    let mut known = targets
        .iter()
        .filter_map(|site| classes.get(site).copied())
        .filter(|id| *id != &base.implementor);
    let first = known.next()?;
    known.all(|other| other == first).then(|| first.clone())
}

/// Project classes with their project bases.
struct Hierarchy<'a> {
    meta: &'a HashMap<TypeId, ClassMeta>,
    bases: HashMap<&'a TypeId, Vec<&'a TypeId>>,
}

/// What a class has, together with what it inherits.
#[derive(Default)]
struct Members<'a> {
    pure: BTreeSet<&'a String>,
    declared: BTreeSet<&'a String>,
    has_macros: bool,
}

impl Members<'_> {
    fn is_incomplete(&self) -> bool {
        !self.has_macros && !self.pure.is_subset(&self.declared)
    }
}

impl<'a> Hierarchy<'a> {
    fn members(&self, id: &TypeId) -> Members<'a> {
        self.members_below(id, &mut HashSet::new())
    }

    /// `seen` stops a class that names itself as a base, through any others.
    fn members_below(&self, id: &TypeId, seen: &mut HashSet<TypeId>) -> Members<'a> {
        let mut found = Members::default();
        let Some(meta) = self.meta.get(id).filter(|_| seen.insert(id.clone())) else {
            return found;
        };
        for base in self.bases.get(id).into_iter().flatten() {
            let inherited = self.members_below(base, seen);
            found.pure.extend(inherited.pure);
            found.declared.extend(inherited.declared);
            found.has_macros |= inherited.has_macros;
        }
        found
            .declared
            .retain(|name| !meta.pure_methods.contains(*name));
        found.pure.extend(&meta.pure_methods);
        found.declared.extend(&meta.declared_methods);
        found.has_macros |= meta.has_macro_members;
        found
    }
}
