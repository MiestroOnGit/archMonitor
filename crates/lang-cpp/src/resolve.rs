use crate::includes::resolve_includes;
use crate::packages::build_directory_packages;
use crate::pending::{Pending, PendingCtor};
use archmonitor_plugin_api::{
    ExtractContext, ImplementationFact, InjectionFact, InjectionSite, LanguageFacts, LanguageId,
    SourceFile, TypeFact, TypeId, TypeKind,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    facts.packages = build_directory_packages(LanguageId::cpp(), files);
    resolve_includes(&LanguageId::cpp(), cx, files, &pending.includes, facts);
    finalize_abstract(pending, facts);
    resolve_implementations(pending, facts);
    resolve_constructors(pending, facts);
}

fn finalize_abstract(pending: &Pending, facts: &mut LanguageFacts) {
    let mut changed = true;
    while changed {
        changed = apply_abstract_pass(pending, facts);
    }
}

fn apply_abstract_pass(pending: &Pending, facts: &mut LanguageFacts) -> bool {
    let snapshot = contract_snapshot(facts);
    let updates = abstract_updates(pending, facts, &snapshot);
    apply_abstract_updates(facts, updates)
}

fn contract_snapshot(facts: &LanguageFacts) -> HashMap<TypeId, bool> {
    facts
        .types
        .iter()
        .map(|ty| (ty.id.clone(), ty.is_contract))
        .collect()
}

fn abstract_updates(
    pending: &Pending,
    facts: &LanguageFacts,
    snapshot: &HashMap<TypeId, bool>,
) -> Vec<(TypeId, bool)> {
    let mut updates = Vec::new();
    for ty in &facts.types {
        if let Some(is_contract) = abstract_contract_flag(pending, facts, snapshot, ty) {
            updates.push((ty.id.clone(), is_contract));
        }
    }
    updates
}

fn abstract_contract_flag(
    pending: &Pending,
    facts: &LanguageFacts,
    snapshot: &HashMap<TypeId, bool>,
    ty: &TypeFact,
) -> Option<bool> {
    if !is_class_like(ty.kind) {
        return None;
    }
    let meta = pending.class_meta.get(&ty.id);
    let direct = meta.map(|m| m.has_pure_virtual).unwrap_or(ty.is_contract);
    let inherits_abstract = inherits_abstract_base(pending, facts, snapshot, ty);
    let unimplemented = meta.map(|m| !m.has_method_body).unwrap_or(false);
    Some(direct || (inherits_abstract && unimplemented))
}

fn is_class_like(kind: TypeKind) -> bool {
    matches!(
        kind,
        TypeKind::Class | TypeKind::Struct | TypeKind::AbstractClass
    )
}

fn inherits_abstract_base(
    pending: &Pending,
    facts: &LanguageFacts,
    snapshot: &HashMap<TypeId, bool>,
    ty: &TypeFact,
) -> bool {
    pending.bases.iter().any(|base| {
        base.implementor == ty.id
            && lookup_type(facts, &base.file, &base.base)
                .and_then(|id| snapshot.get(&id).copied())
                .unwrap_or(false)
    })
}

fn apply_abstract_updates(facts: &mut LanguageFacts, updates: Vec<(TypeId, bool)>) -> bool {
    let mut changed = false;
    for (id, is_contract) in updates {
        if apply_one_abstract(facts, &id, is_contract) {
            changed = true;
        }
    }
    changed
}

fn apply_one_abstract(facts: &mut LanguageFacts, id: &TypeId, is_contract: bool) -> bool {
    let Some(ty) = facts.types.iter_mut().find(|ty| ty.id == *id) else {
        return false;
    };
    let changed = ty.is_contract != is_contract;
    ty.is_contract = is_contract;
    ty.is_concrete = !is_contract;
    if is_contract {
        ty.kind = TypeKind::AbstractClass;
    }
    changed
}

fn resolve_implementations(pending: &Pending, facts: &mut LanguageFacts) {
    let concrete = concrete_types(facts);
    for base in &pending.bases {
        record_implementation(&concrete, base, facts);
    }
}

fn concrete_types(facts: &LanguageFacts) -> HashSet<TypeId> {
    facts
        .types
        .iter()
        .filter(|ty| ty.is_concrete)
        .map(|ty| ty.id.clone())
        .collect()
}

fn record_implementation(
    concrete: &HashSet<TypeId>,
    base: &crate::pending::PendingBase,
    facts: &mut LanguageFacts,
) {
    if !concrete.contains(&base.implementor) {
        return;
    }
    let Some(contract) = lookup_type(facts, &base.file, &base.base) else {
        return;
    };
    if contract == base.implementor {
        return;
    }
    facts.implementations.push(ImplementationFact {
        implementor: base.implementor.clone(),
        contract,
        file: base.file.clone(),
        line: base.line,
    });
}

fn resolve_constructors(pending: &Pending, facts: &mut LanguageFacts) {
    let chosen = group_constructors(pending, facts);
    for (type_id, ctors) in chosen {
        emit_constructor_injections(&type_id, &ctors, facts);
    }
}

fn group_constructors<'a>(
    pending: &'a Pending,
    facts: &LanguageFacts,
) -> HashMap<TypeId, Vec<&'a PendingCtor>> {
    let mut chosen: HashMap<TypeId, Vec<&PendingCtor>> = HashMap::new();
    for ctor in &pending.constructors {
        if let Some(type_id) = constructor_type_id(facts, ctor) {
            chosen.entry(type_id).or_default().push(ctor);
        }
    }
    chosen
}

fn constructor_type_id(facts: &LanguageFacts, ctor: &PendingCtor) -> Option<TypeId> {
    lookup_type(facts, &ctor.file, &ctor.qualified_class)
        .or_else(|| lookup_type(facts, &ctor.file, &ctor.class_name))
}

fn emit_constructor_injections(
    type_id: &TypeId,
    ctors: &[&PendingCtor],
    facts: &mut LanguageFacts,
) {
    let has_definition = ctors.iter().any(|ctor| ctor.is_definition);
    for ctor in ctors {
        if has_definition && !ctor.is_definition {
            continue;
        }
        facts.injections.push(InjectionFact {
            type_id: type_id.clone(),
            site: InjectionSite::Constructor,
            collaborator_count: ctor.collaborators.len() as u32,
            collaborators: ctor.collaborators.clone(),
            file: ctor.file.clone(),
            line: ctor.line,
        });
    }
}

fn lookup_type(facts: &LanguageFacts, file: &Path, name: &str) -> Option<TypeId> {
    let simple = name.rsplit("::").next().unwrap_or(name);
    let candidates: Vec<&TypeFact> = facts
        .types
        .iter()
        .filter(|ty| ty.qualified_name == name || ty.name == simple)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if let Some(same) = same_file_candidate(&candidates, file, name, simple) {
        return Some(same);
    }
    if let Some(included) = included_candidate(facts, file, &candidates) {
        return Some(included);
    }
    unique_or_same_dir(candidates, file)
}

fn same_file_candidate(
    candidates: &[&TypeFact],
    file: &Path,
    name: &str,
    simple: &str,
) -> Option<TypeId> {
    candidates
        .iter()
        .find(|ty| ty.file == file && (ty.qualified_name == name || ty.name == simple))
        .map(|ty| ty.id.clone())
}

fn included_candidate(
    facts: &LanguageFacts,
    file: &Path,
    candidates: &[&TypeFact],
) -> Option<TypeId> {
    let edge = facts.edges.iter().find(|edge| {
        edge.from_file == file
            && edge
                .to_file
                .as_ref()
                .map(|path| candidates.iter().any(|ty| ty.file == *path))
                .unwrap_or(false)
    })?;
    let path = edge.to_file.as_ref()?;
    candidates
        .iter()
        .find(|ty| ty.file == *path)
        .map(|ty| ty.id.clone())
}

fn unique_or_same_dir(candidates: Vec<&TypeFact>, file: &Path) -> Option<TypeId> {
    if candidates.len() == 1 {
        return Some(candidates[0].id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}
