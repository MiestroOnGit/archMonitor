mod cycle_a;
mod cycle_b;
mod wide;

pub trait Orphan {
    fn run(&self);
}

pub use cycle_a::CycleA;
pub use cycle_b::CycleB;
pub use wide::WideService;
