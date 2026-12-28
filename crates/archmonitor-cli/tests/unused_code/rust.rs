use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "a function of another type with the same name is no use",
        files: &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/main.rs",
                r"struct Cart;
struct Order;
impl Cart {
    fn new() -> Self { Cart }
    fn total(&self) -> u32 { 1 }
}
impl Order {
    fn new() -> Self { Order }
    fn total(&self) -> u32 { 2 }
}
fn main() {
    let _cart = Cart;
    let order = Order::new();
    order.total();
}
",
            ),
        ],
        reported: &["shop::Cart::new", "shop::Cart::total"],
    },
    Case {
        name: "a macro with plain arguments is read like a call",
        files: &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/main.rs",
                r#"struct Cart;
struct Order;
impl Cart {
    fn total(&self) -> u32 { 1 }
    fn size(&self) -> u32 { 1 }
}
impl Order {
    fn total(&self) -> u32 { 2 }
    fn size(&self) -> u32 { 2 }
}
fn format() {}
fn main() {
    let cart = Cart;
    let order = Order;
    println!("{} {size}", order.total(), size = 1);
    let sizes = vec![order.size()];
    let _ = format!("{sizes:?}");
    select! { cart.size() => 1 }
}
"#,
            ),
        ],
        reported: &["shop::Cart::total", "shop::format"],
    },
    Case {
        name: "traits, derives, tests, and names in macros",
        files: &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/main.rs",
                r#"trait Price {
    fn amount(&self) -> u32;
    fn unused(&self) -> u32;
}
struct Fixed;
impl Price for Fixed {
    fn amount(&self) -> u32 { 1 }
    fn unused(&self) -> u32 { 1 }
}
impl std::fmt::Display for Fixed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) }
}
fn in_macro() -> u32 { 1 }
fn nowhere() -> u32 { 1 }
#[test]
fn works() {}
fn main() {
    let price: Box<dyn Price> = Box::new(Fixed);
    println!("{} {}", price.amount(), in_macro());
}
"#,
            ),
        ],
        reported: &["shop::Price::unused", "shop::nowhere"],
    },
    Case {
        name: "functions in modules, as values, and for other languages",
        files: &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/main.rs",
                r#"mod cart;
mod order;
use order::size as order_size;
#[no_mangle]
pub extern "C" fn plugin_start() {}
fn main() {
    let sizes = [1].map(cart::twice);
    cart::open();
    order_size();
}
"#,
            ),
            (
                "src/cart.rs",
                "pub fn open() {}\npub fn size() {}\npub fn twice(n: u32) -> u32 { n }\n",
            ),
            ("src/order.rs", "pub fn size() {}\npub fn close() {}\n"),
        ],
        reported: &["shop::cart::size", "shop::order::close"],
    },
    Case {
        name: "a function of another module with the same name is no use",
        files: &[
            (
                "Cargo.toml",
                r##"[package]
name = "shop"
version = "0.1.0"
"##,
            ),
            (
                "src/main.rs",
                r##"mod cart;
mod order;
use order::name as order_name;
use order::{self as o, first};
fn main() {
    order::size();
    crate::order::last();
    o::next();
    order_name();
    first();
    std::mem::swap(&mut 1, &mut 2);
}
"##,
            ),
            (
                "src/cart.rs",
                r##"pub fn size() {}
pub fn name() {}
pub fn first() {}
pub fn last() {}
pub fn next() {}
pub fn swap() {}
"##,
            ),
            (
                "src/order.rs",
                r##"pub fn size() {}
pub fn name() {}
pub fn first() {}
pub fn last() {}
pub fn next() {}
"##,
            ),
        ],
        reported: &[
            "shop::cart::size",
            "shop::cart::name",
            "shop::cart::first",
            "shop::cart::last",
            "shop::cart::next",
            "shop::cart::swap",
        ],
    },
    Case {
        name: "a module may have the function of another one",
        files: &[
            (
                "Cargo.toml",
                r##"[package]
name = "shop"
version = "0.1.0"
"##,
            ),
            (
                "src/lib.rs",
                r##"pub mod cart;
pub mod other;
pub mod page;
mod parts;
pub mod prelude {
    pub use crate::parts::name;
}
"##,
            ),
            (
                "src/parts.rs",
                r##"pub fn size() {}
pub fn name() {}
pub fn first() {}
"##,
            ),
            (
                "src/cart.rs",
                r##"pub use crate::parts::size;
pub use crate::parts::*;
"##,
            ),
            (
                "src/other/mod.rs",
                r##"pub mod cart;
pub mod prelude;
"##,
            ),
            (
                "src/other/cart.rs",
                r##"pub fn size() {}
pub fn first() {}
"##,
            ),
            (
                "src/other/prelude.rs",
                r##"pub fn name() {}
"##,
            ),
            (
                "src/page.rs",
                r##"use crate::{cart, prelude};
#[no_mangle]
pub extern "C" fn page() {
    cart::size();
    cart::first();
    prelude::name();
}
"##,
            ),
        ],
        reported: &[],
    },
    Case {
        name: "a function of a crate, and one for another platform",
        files: &[
            (
                "Cargo.toml",
                r##"[package]
name = "shop"
version = "0.1.0"
"##,
            ),
            (
                "src/lib.rs",
                r##"pub mod order;
pub fn size() {}
#[cfg(unix)]
use std::fs::read;
#[cfg(not(unix))]
fn read() {}
#[no_mangle]
pub extern "C" fn page() {
    read();
}
"##,
            ),
            (
                "src/order.rs",
                r##"pub fn size() {}
pub fn name() {}
"##,
            ),
            (
                "src/main.rs",
                r##"fn main() {
    shop::size();
    shop::order::name();
}
"##,
            ),
        ],
        reported: &["shop::order::size"],
    },
];
