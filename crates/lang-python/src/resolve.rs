use crate::collect::injections::PLAIN_TYPES;
use crate::contracts::resolve_contracts;
use crate::modules::ModuleIndex;
use crate::packages::{build_directory_packages, package_id_for_file};
use crate::pending::{Pending, PendingImport};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, LanguageFacts, LanguageId, SourceFile,
    UnresolvedDependency,
};
use std::collections::HashSet;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    facts.packages = build_directory_packages(LanguageId::python(), files);
    resolve_imports(cx, files, pending, facts);
    resolve_contracts(pending, facts);
    pending.data_types.drop_collaborators(&PLAIN_TYPES, facts);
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
            in_test: false,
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
        in_test: false,
        type_only: import.type_only,
    });
}

fn import_target_label(import: &PendingImport) -> String {
    if import.relative_level > 0 {
        format!("{}{}", ".".repeat(import.relative_level), import.module)
    } else {
        import.module.clone()
    }
}
