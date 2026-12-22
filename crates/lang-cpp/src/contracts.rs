//! Which classes are abstract, and which classes implement them.

use crate::lookup::lookup_type;
use crate::pending::{ClassMeta, Pending};
use crate::syntax::{function_info, is_member_declaration, is_type_specifier, FunctionInfo};
use archmonitor_plugin_api::{ImplementationFact, LanguageFacts, TypeFact, TypeId, TypeKind};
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

pub(crate) fn resolve_contracts(pending: &Pending, facts: &mut LanguageFacts) {
    let implementations = implementations(pending, facts);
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

fn implementations(pending: &Pending, facts: &LanguageFacts) -> Vec<ImplementationFact> {
    let bases = pending.bases.iter();
    bases
        .filter_map(|base| {
            Some(ImplementationFact {
                implementor: base.implementor.clone(),
                contract: lookup_type(facts, &base.file, &base.base)?,
                file: base.file.clone(),
                line: base.line,
            })
        })
        .filter(|item| item.contract != item.implementor)
        .collect()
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
