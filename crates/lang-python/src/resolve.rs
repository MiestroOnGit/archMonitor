use crate::modules::ModuleIndex;
use crate::packages::{build_directory_packages, package_id_for_file};
use crate::pending::{Pending, PendingImport};
use crate::syntax::resolve_alias;
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, ImplementationFact, LanguageFacts, LanguageId,
    SourceFile, TypeFact, TypeId, TypeKind, UnresolvedDependency,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    facts.packages = build_directory_packages(LanguageId::python(), files);
    resolve_imports(cx, files, pending, facts);
    finalize_contracts(pending, facts);
    resolve_implementations(pending, facts);
}

fn resolve_imports(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    let index = ModuleIndex::build(cx, files);
    let mut seen_edges: HashSet<(String, String, u32, String)> = HashSet::new();
    for import in &pending.imports {
        record_import(&index, import, facts, &mut seen_edges);
    }
}

fn record_import(
    index: &ModuleIndex,
    import: &PendingImport,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
) {
    let resolved = index.resolve(import);
    if resolved.is_empty() {
        facts.unresolved.push(UnresolvedDependency {
            from_package: Some(import.from_package.clone()),
            from_file: import.from_file.clone(),
            line: import.line,
            target: import_target_label(import),
            external: index.is_external(import),
        });
        return;
    }
    for target in resolved {
        push_import_edge(import, &target, facts, seen_edges);
    }
}

fn push_import_edge(
    import: &PendingImport,
    target: &SourceFile,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
) {
    if target.relative_path == import.from_file {
        return;
    }
    let key = (
        slash_path(&import.from_file),
        slash_path(&target.relative_path),
        import.line,
        import_target_label(import),
    );
    if !seen_edges.insert(key) {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package: import.from_package.clone(),
        from_file: import.from_file.clone(),
        to_package: package_id_for_file(&target.relative_path),
        to_file: Some(target.relative_path.clone()),
        line: import.line,
        raw_target: import_target_label(import),
    });
}

fn import_target_label(import: &PendingImport) -> String {
    if import.relative_level > 0 {
        format!("{}{}", ".".repeat(import.relative_level), import.module)
    } else {
        import.module.clone()
    }
}

fn finalize_contracts(pending: &Pending, facts: &mut LanguageFacts) {
    let mut changed = true;
    while changed {
        changed = apply_contract_pass(pending, facts);
    }
}

fn apply_contract_pass(pending: &Pending, facts: &mut LanguageFacts) -> bool {
    let snapshot: HashMap<TypeId, bool> = facts
        .types
        .iter()
        .map(|ty| (ty.id.clone(), ty.is_contract))
        .collect();
    let updates: Vec<_> = facts
        .types
        .iter()
        .map(|ty| contract_update(pending, facts, ty, &snapshot))
        .collect();
    let mut changed = false;
    for update in updates {
        if apply_contract_update(facts, update) {
            changed = true;
        }
    }
    changed
}

struct ContractUpdate {
    id: TypeId,
    is_contract: bool,
    protocol: bool,
}

fn contract_update(
    pending: &Pending,
    facts: &LanguageFacts,
    ty: &TypeFact,
    snapshot: &HashMap<TypeId, bool>,
) -> ContractUpdate {
    let meta = pending.class_meta.get(&ty.id);
    let direct = meta.map(|m| m.direct_contract).unwrap_or(ty.is_contract)
        || meta.map(|m| m.has_abstractmethod).unwrap_or(false);
    let inherits_contract = inherits_contract(pending, facts, ty, snapshot);
    let empty_subclass = meta
        .map(|m| m.method_count == 0 && inherits_contract)
        .unwrap_or(false);
    ContractUpdate {
        id: ty.id.clone(),
        is_contract: direct || empty_subclass,
        protocol: meta.map(|m| m.protocol).unwrap_or(false),
    }
}

fn inherits_contract(
    pending: &Pending,
    facts: &LanguageFacts,
    ty: &TypeFact,
    snapshot: &HashMap<TypeId, bool>,
) -> bool {
    pending.bases.iter().any(|base| {
        base.implementor == ty.id
            && lookup_type(facts, &base.file, &base.base, pending)
                .and_then(|id| snapshot.get(&id).copied())
                .unwrap_or(false)
    })
}

fn apply_contract_update(facts: &mut LanguageFacts, update: ContractUpdate) -> bool {
    let Some(ty) = facts.types.iter_mut().find(|ty| ty.id == update.id) else {
        return false;
    };
    let changed = ty.is_contract != update.is_contract;
    ty.is_contract = update.is_contract;
    ty.is_concrete = !update.is_contract;
    ty.kind = class_kind(update.protocol, update.is_contract);
    changed
}

fn class_kind(protocol: bool, is_contract: bool) -> TypeKind {
    if protocol {
        TypeKind::Interface
    } else if is_contract {
        TypeKind::AbstractClass
    } else {
        TypeKind::Class
    }
}

fn resolve_implementations(pending: &Pending, facts: &mut LanguageFacts) {
    let concrete: HashSet<TypeId> = facts
        .types
        .iter()
        .filter(|ty| ty.is_concrete)
        .map(|ty| ty.id.clone())
        .collect();
    for base in &pending.bases {
        push_implementation(pending, facts, &concrete, base);
    }
}

fn push_implementation(
    pending: &Pending,
    facts: &mut LanguageFacts,
    concrete: &HashSet<TypeId>,
    base: &crate::pending::PendingBase,
) {
    if !concrete.contains(&base.implementor) {
        return;
    }
    let Some(contract) = lookup_type(facts, &base.file, &base.base, pending) else {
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

fn lookup_type(
    facts: &LanguageFacts,
    file: &Path,
    base: &str,
    pending: &Pending,
) -> Option<TypeId> {
    let aliases = pending.aliases.get(file);
    let resolved = aliases
        .map(|map| resolve_alias(base, map))
        .unwrap_or_else(|| base.to_string());
    let simple = resolved.rsplit('.').next().unwrap_or(&resolved);
    let candidates = matching_types(facts, simple, &resolved, base);
    if candidates.is_empty() {
        return None;
    }
    if let Some(same_file) = candidates.iter().find(|ty| ty.file == file) {
        return Some(same_file.id.clone());
    }
    if let Some(id) = lookup_via_edge(facts, file, &resolved, base, simple, &candidates) {
        return Some(id);
    }
    unique_or_same_dir(candidates, file)
}

fn matching_types<'a>(
    facts: &'a LanguageFacts,
    simple: &str,
    resolved: &str,
    base: &str,
) -> Vec<&'a TypeFact> {
    facts
        .types
        .iter()
        .filter(|ty| {
            ty.name == simple || ty.qualified_name == resolved || ty.qualified_name == base
        })
        .collect()
}

fn lookup_via_edge(
    facts: &LanguageFacts,
    file: &Path,
    resolved: &str,
    base: &str,
    simple: &str,
    candidates: &[&TypeFact],
) -> Option<TypeId> {
    let edge_file = facts.edges.iter().find(|edge| {
        edge.from_file == file && edge_matches_base(edge, resolved, base, simple, candidates)
    })?;
    let path = edge_file.to_file.as_ref()?;
    candidates
        .iter()
        .find(|ty| ty.file == *path)
        .map(|ty| ty.id.clone())
}

fn edge_matches_base(
    edge: &archmonitor_plugin_api::EdgeFact,
    resolved: &str,
    base: &str,
    simple: &str,
    candidates: &[&TypeFact],
) -> bool {
    if edge.raw_target == resolved || edge.raw_target == base {
        return true;
    }
    edge.to_file
        .as_ref()
        .map(|path| {
            candidates
                .iter()
                .any(|ty| ty.file == *path && ty.name == simple)
        })
        .unwrap_or(false)
}

fn unique_or_same_dir(mut candidates: Vec<&TypeFact>, file: &Path) -> Option<TypeId> {
    if candidates.len() == 1 {
        return Some(candidates.remove(0).id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}
