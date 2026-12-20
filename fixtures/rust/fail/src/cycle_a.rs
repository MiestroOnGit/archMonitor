use crate::cycle_b::CycleB;

pub struct CycleA {
    other: Option<Box<CycleB>>,
}

impl CycleA {
    pub fn new() -> Self {
        Self { other: None }
    }
}
