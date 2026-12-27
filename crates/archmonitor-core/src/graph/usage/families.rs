//! Functions that stand for each other in a call: a method, those that override it, and
//! the symbols of an index for them.

/// Members are numbers. Two of them are in one family once they are joined.
#[derive(Debug)]
pub(super) struct Families {
    parents: Vec<usize>,
    is_used: Vec<bool>,
}

impl Families {
    pub(super) fn new(members: usize) -> Self {
        Self {
            parents: (0..members).collect(),
            is_used: vec![false; members],
        }
    }

    pub(super) fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.find(one), self.find(other));
        self.parents[other] = one;
        self.is_used[one] |= self.is_used[other];
    }

    /// The member that stands for the family of another one.
    pub(super) fn find(&mut self, mut member: usize) -> usize {
        while self.parents[member] != member {
            self.parents[member] = self.parents[self.parents[member]];
            member = self.parents[member];
        }
        member
    }

    pub(super) fn mark_used(&mut self, member: usize) {
        let family = self.find(member);
        self.is_used[family] = true;
    }

    pub(super) fn is_used(&mut self, member: usize) -> bool {
        let family = self.find(member);
        self.is_used[family]
    }
}

#[cfg(test)]
mod tests {
    use super::Families;

    #[test]
    fn a_use_of_one_member_counts_for_its_family() {
        let mut families = Families::new(4);
        families.join(0, 1);
        families.mark_used(1);
        families.join(2, 1);
        let used: Vec<bool> = (0..4).map(|member| families.is_used(member)).collect();
        assert_eq!(used, [true, true, true, false]);
    }
}
