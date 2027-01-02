//! `expect` declarations and the `actual` ones that fill them in per platform.
//! Together they are one type, which the `expect` declaration stands for.

use crate::collect::PendingFile;
use crate::syntax::qualify;
use crate::types::{Half, PlatformType};
use archmonitor_plugin_api::{LanguageFacts, TypeId};
use std::collections::{HashMap, HashSet};

/// Let each `expect` declaration stand for its `actual` ones, so that
/// implementations are neither split between them nor counted once per platform.
/// Returns the declarations that no longer stand for a type.
pub(crate) fn join_halves(files: &mut [PendingFile], facts: &mut LanguageFacts) -> HashSet<TypeId> {
    let expected: HashMap<String, TypeId> = halves(files, Half::Expect)
        .map(|ty| (ty.qualified_name.clone(), ty.id.clone()))
        .collect();
    let joined: HashMap<TypeId, TypeId> = halves(files, Half::Actual)
        .filter_map(|ty| Some((ty.id.clone(), expected.get(&ty.qualified_name)?.clone())))
        .collect();
    let aliased: HashSet<&TypeId> = files
        .iter()
        .flat_map(|file| {
            let aliases = file.type_aliases.iter();
            aliases.filter_map(|(name, _)| expected.get(&qualify(&file.package, name)))
        })
        .collect();
    for ty in &mut facts.types {
        // `actual typealias Lock = java.util.concurrent.locks.Lock` leaves the
        // implementations to a library.
        ty.is_contract &= !joined.contains_key(&ty.id) && !aliased.contains(&ty.id);
        ty.is_concrete &= !joined.contains_key(&ty.id);
    }
    for supertype in files
        .iter_mut()
        .flat_map(|file| file.supertypes.iter_mut().chain(&mut file.type_uses))
    {
        if let Some(id) = joined.get(&supertype.implementor) {
            supertype.implementor = id.clone();
        }
    }
    joined.into_keys().collect()
}

fn halves(files: &[PendingFile], half: Half) -> impl Iterator<Item = &PlatformType> {
    let types = files.iter().flat_map(|file| &file.platform_types);
    types.filter(move |ty| ty.half == half)
}
