use crate::contracts::resolve_contracts;
use crate::lookup::lookup_type;
use crate::pending::{Pending, PendingCtor};
use crate::plain::PLAIN_TYPES;
use archmonitor_plugin_api::{
    ExtractContext, InjectionFact, InjectionSite, LanguageFacts, LanguageId, SourceFile, TypeId,
    TypeKind,
};
use extract_common::c_family::{build_directory_packages, resolve_includes};
use extract_common::DataTypes;
use std::collections::HashSet;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    facts.packages = build_directory_packages(LanguageId::cpp(), files);
    resolve_includes(&LanguageId::cpp(), cx, files, &pending.includes, facts);
    resolve_contracts(pending, facts);
    resolve_constructors(pending, facts);
    let mut data_types = DataTypes::default();
    for ty in facts.types.iter().filter(|ty| ty.kind == TypeKind::Enum) {
        data_types.declare(&ty.name, Vec::new());
    }
    data_types.drop_collaborators(&PLAIN_TYPES, facts);
}

/// One injection for each constructor, in the order of the source, so every
/// run gives the same facts.
fn resolve_constructors(pending: &Pending, facts: &mut LanguageFacts) {
    let constructors: Vec<(TypeId, &PendingCtor)> = pending
        .constructors
        .iter()
        .filter_map(|ctor| Some((constructor_type_id(facts, ctor)?, ctor)))
        .collect();
    // The declarations of a class whose constructors have a body somewhere
    // would only repeat them.
    let defined: HashSet<&TypeId> = constructors
        .iter()
        .filter(|(_, ctor)| ctor.is_definition)
        .map(|(type_id, _)| type_id)
        .collect();
    for (type_id, ctor) in &constructors {
        if ctor.is_definition || !defined.contains(type_id) {
            facts.injections.push(constructor_injection(type_id, ctor));
        }
    }
}

fn constructor_type_id(facts: &LanguageFacts, ctor: &PendingCtor) -> Option<TypeId> {
    lookup_type(facts, &ctor.file, &ctor.qualified_class)
        .or_else(|| lookup_type(facts, &ctor.file, &ctor.class_name))
}

fn constructor_injection(type_id: &TypeId, ctor: &PendingCtor) -> InjectionFact {
    InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Constructor,
        collaborator_count: ctor.collaborators.len() as u32,
        collaborators: ctor.collaborators.clone(),
        file: ctor.file.clone(),
        line: ctor.line,
    }
}
