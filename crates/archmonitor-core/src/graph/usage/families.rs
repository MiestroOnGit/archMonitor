//! Functions that stand for each other in a call: a method, those that override it, and
//! the symbols of an index for them.

/// A possible production use rules out a test-only finding. An ambiguous
/// reference in a test counts as a use but cannot prove a test-only caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Use {
    None,
    PossibleTest,
    Test,
    Production,
}

impl Use {
    pub(super) fn confirmed(
        name: &archmonitor_plugin_api::NameUse,
        candidates: &[usize],
        facts: &archmonitor_plugin_api::UsageFacts,
    ) -> bool {
        use archmonitor_plugin_api::UseTarget;
        let [index] = candidates else { return false };
        match name.target {
            UseTarget::Declarations(_) => true,
            UseTarget::Unknown => {
                name.arguments.is_some() && facts.declarations[*index].owner.is_none()
            }
            UseTarget::Outside | UseTarget::Mention => false,
        }
    }
}

/// Members are numbers. Two of them are in one family once they are joined.
#[derive(Debug)]
pub(super) struct Families {
    parents: Vec<usize>,
    uses: Vec<Use>,
}

impl Families {
    pub(super) fn new(members: usize) -> Self {
        Self {
            parents: (0..members).collect(),
            uses: vec![Use::None; members],
        }
    }

    pub(super) fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.find(one), self.find(other));
        self.parents[other] = one;
        self.uses[one] = self.uses[one].max(self.uses[other]);
    }

    /// The member that stands for the family of another one.
    pub(super) fn find(&mut self, mut member: usize) -> usize {
        while self.parents[member] != member {
            self.parents[member] = self.parents[self.parents[member]];
            member = self.parents[member];
        }
        member
    }

    pub(super) fn mark_used(&mut self, member: usize, kind: Use) {
        let family = self.find(member);
        self.uses[family] = self.uses[family].max(kind);
    }

    pub(super) fn usage(&mut self, member: usize) -> Use {
        let family = self.find(member);
        self.uses[family]
    }
}

#[cfg(test)]
mod tests {
    use super::{Families, Use};

    #[test]
    fn a_use_of_one_member_counts_for_its_family() {
        let mut families = Families::new(4);
        families.join(0, 1);
        families.mark_used(1, Use::Test);
        families.join(2, 1);
        assert_eq!(families.usage(2), Use::Test);
        assert_eq!(families.usage(3), Use::None);
        families.mark_used(2, Use::Production);
        assert_eq!(families.usage(0), Use::Production);
    }
}
