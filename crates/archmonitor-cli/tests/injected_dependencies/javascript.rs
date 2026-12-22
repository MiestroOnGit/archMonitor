use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "defaults tell plain parameters",
        source: "class Service { constructor(a = 3, b = 'x', c = true, d = -1, e = `y`) {} }",
        collaborators: 0,
    },
    Case {
        name: "a parameter without a type may be a collaborator",
        source:
            "class Service { constructor(a, b = null, c = {}, { d, e }, /* the rest */ ...f) {} }",
        collaborators: 5,
    },
];
