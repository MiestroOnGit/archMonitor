use crate::contracts::resolve_contracts;
use crate::includes::resolve_includes;
use crate::lookup::lookup_type;
use crate::packages::build_directory_packages;
use crate::pending::{Pending, PendingCtor};
use crate::plain::PLAIN_TYPES;
use archmonitor_plugin_api::{
    ExtractContext, InjectionFact, InjectionSite, LanguageFacts, LanguageId, SourceFile, TypeId,
    TypeKind,
};
use extract_common::DataTypes;
use std::collections::HashMap;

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
