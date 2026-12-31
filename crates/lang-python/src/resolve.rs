use crate::collect::injections::PLAIN_TYPES;
use crate::contracts::resolve_contracts;
use crate::modules::ModuleIndex;
use crate::packages::{build_directory_packages, package_id_for_file};
use crate::pending::{Pending, PendingImport};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, LanguageFacts, LanguageId, SourceFile, SourceLinks,
    UnresolvedDependency,
};
use std::collections::HashSet;
use std::path::Path;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = build_directory_packages(LanguageId::python(), files);
    resolve_imports(cx, files, pending, facts, links);
    resolve_contracts(pending, facts, links);
    pending
        .data_types
        .drop_indexed(&PLAIN_TYPES, facts, links, &pending.injection_sites);
    for injection in &mut facts.injections {
        for label in &mut injection.collaborators {
            label.retain(|ch| ch != '\0');
        }
    }
}

fn resolve_imports(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let index = ModuleIndex::build(cx, files);
    let mut seen_edges: HashSet<(String, String, u32, String)> = HashSet::new();
    for import in &pending.imports {
        record_import(&index, import, facts, &mut seen_edges, links);
    }
}

fn record_import(
    index: &ModuleIndex,
    import: &PendingImport,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
    links: Option<&dyn SourceLinks>,
) {
    let resolved = index.resolve(import, links);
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
        push_import_edge(import, target, facts, seen_edges);
    }
}

fn push_import_edge(
    import: &PendingImport,
    target: &Path,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
) {
    if target == import.from_file {
        return;
    }
    let key = (
        slash_path(&import.from_file),
        slash_path(target),
        import.line,
        import_target_label(import),
    );
    if !seen_edges.insert(key) {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package: import.from_package.clone(),
        from_file: import.from_file.clone(),
        to_package: package_id_for_file(target),
        to_file: Some(target.to_path_buf()),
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
