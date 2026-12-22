//! Types of the project that carry data, such as records and enums. A dependency on
//! one is no dependency on a service.

use crate::plain::PlainTypes;
use archmonitor_plugin_api::{InjectionSite, LanguageFacts, TypeFact};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct DataTypes {
    declared: Vec<DataType>,
}

struct DataType {
    name: String,
    /// The types inside it, which have to be data, too.
    parts: Vec<String>,
}

impl DataTypes {
    /// Adds a type by its simple name. `parts` is empty when the declaration alone
    /// tells that it is data, as for a record.
    pub fn declare(&mut self, name: &str, parts: Vec<String>) {
        self.declared.push(DataType {
            name: name.to_string(),
            parts,
        });
    }

    /// Leaves out the collaborators whose type carries data: `Status` or
    /// `List<Order>`, but not `Map<Status, Handler>`.
    pub fn drop_collaborators(&self, plain: &PlainTypes, facts: &mut LanguageFacts) {
        let names = self.names(plain, &facts.types);
        for injection in &mut facts.injections {
            injection
                .collaborators
                .retain(|ty| !plain.holds_data(ty, &names));
            injection.collaborator_count = injection.collaborators.len() as u32;
        }
        facts
            .injections
            .retain(|it| it.site != InjectionSite::Field || it.collaborator_count > 0);
    }

    /// The names that only stand for data. A name that another type shares is not
    /// one of them, because nothing here tells which of the two is meant.
    fn names(&self, plain: &PlainTypes, types: &[TypeFact]) -> HashSet<&str> {
        let mut others: HashMap<&str, usize> = HashMap::new();
        for ty in types {
            *others.entry(&ty.name).or_default() += 1;
        }
        for ty in &self.declared {
            let count = others.entry(&ty.name).or_default();
            *count = count.saturating_sub(1);
        }
        let mut names: HashSet<&str> = self
            .declared
            .iter()
            .map(|ty| ty.name.as_str())
            .filter(|name| others[name] == 0)
            .collect();
        // Dropping one name can tell that a type which contains it is no data, either.
        loop {
            let holds_more = |ty: &&DataType| {
                names.contains(ty.name.as_str())
                    && !ty.parts.iter().all(|part| is_data(plain, part, &names))
            };
            let dropped: Vec<&DataType> = self.declared.iter().filter(holds_more).collect();
            if dropped.is_empty() {
                return names;
            }
            for ty in dropped {
                names.remove(ty.name.as_str());
            }
        }
    }
}

fn is_data(plain: &PlainTypes, part: &str, names: &HashSet<&str>) -> bool {
    plain.holds(part) || plain.holds_data(part, names)
}
