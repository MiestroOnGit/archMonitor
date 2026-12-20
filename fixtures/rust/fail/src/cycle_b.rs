use crate::cycle_a::CycleA;

pub struct CycleB {
    other: Option<Box<CycleA>>,
}

impl CycleB {
    pub fn new() -> Self {
        Self { other: None }
    }
}
