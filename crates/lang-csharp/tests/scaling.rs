//! Dotted names in a long method.
//!
//! In `Customer.Address`, `Customer` may be a namespace or a value, so the names that
//! the method declares decide. Reading them must not start over for each dotted name.
//! Time depends on the machine, so the work is counted in allocations instead, on all
//! threads. This file has one test, because another one would count, too.

mod common;

use common::{extract, source};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

/// The system allocator, which also counts what the program asks for.
struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// SAFETY: every request goes to the system allocator unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// What it costs to extract a method of `lines` lines, each with two dotted names. One
/// starts with a namespace and the other with a variable of the method.
fn allocations_to_extract(lines: usize) -> u64 {
    let body = "    Use(Customer.Address, Supplier.Address);\n".repeat(lines);
    let code = format!(
        "namespace Shop.Orders;\nclass Order {{\n  void F() {{\n{body}    var Supplier = Find();\n  }}\n}}\n"
    );
    let files = vec![
        source(
            "src/Customer.cs",
            "namespace Shop.Customer;\npublic class Address {}\n",
        ),
        source(
            "src/Supplier.cs",
            "namespace Shop.Supplier;\npublic class Address {}\n",
        ),
        source("src/Order.cs", &code),
    ];
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    let facts = extract(files);
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    let targets = facts.edges.iter().map(|edge| edge.raw_target.as_str());
    assert_eq!(
        targets.collect::<Vec<_>>(),
        vec!["Shop.Customer.Address"; lines]
    );
    after - before
}

#[test]
fn the_cost_of_a_dotted_name_does_not_grow_with_its_method() {
    // The first run also starts the worker threads.
    allocations_to_extract(1);
    let small = allocations_to_extract(100);
    let large = allocations_to_extract(400);
    // Four times the lines need four times the work, and some room. A search through
    // the method for each dotted name needed about fifteen times as much.
    assert!(
        large <= small * 6,
        "100 lines took {small} allocations, 400 lines took {large}"
    );
}
