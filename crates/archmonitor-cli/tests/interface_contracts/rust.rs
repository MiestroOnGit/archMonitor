use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "blanket impl",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Named { fn n(&self); }
impl<T: std::fmt::Debug> Named for T { fn n(&self) {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "extension trait on foreign types",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait StrExt { fn n(&self); }
impl StrExt for str { fn n(&self) {} }
pub trait VecExt { fn n(&self); }
impl<T> VecExt for Vec<T> { fn n(&self) {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "impl for tuple, array, ref, fn, dyn",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait A {}
impl A for (u8, u8) {}
pub trait B {}
impl B for [u8; 4] {}
pub trait C {}
impl C for &u8 {}
pub trait D {}
impl D for fn(u8) {}
pub trait E {}
impl E for dyn std::fmt::Debug {}
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "impl in macro_rules",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Zero { fn z() -> Self; }
macro_rules! zero { ($($t:ty),*) => { $(impl Zero for $t { fn z() -> Self { 0 } })* } }
zero!(u8, u16);
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "unsafe / generic / marker trait, own type",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub unsafe trait Raw {}
pub struct S;
unsafe impl Raw for S {}
pub trait Conv<T> { fn c(&self) -> T; }
impl Conv<u8> for S { fn c(&self) -> u8 { 0 } }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "ordinary lonely trait",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
",
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "only a negative impl",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
pub struct S;
impl !Port for S {}
",
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "forwarding impls only",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
impl<T: Port + ?Sized> Port for Box<T> { fn x(&self) {} }
impl<T> Port for &T where T: Port { fn x(&self) {} }
impl Port for std::sync::Arc<dyn Port> { fn x(&self) {} }
",
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "forwarding plus a real one",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
pub struct A;
impl Port for A { fn x(&self) {} }
impl<T: Port> Port for &T { fn x(&self) {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "own decorator struct",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
pub struct Retry<T>(T);
impl<T: Port> Port for Retry<T> { fn x(&self) {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "closure blanket impl",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Handler { fn h(&self, x: u8); }
impl<F: Fn(u8)> Handler for F { fn h(&self, x: u8) { self(x) } }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "derive macro",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Describe { fn d(&self); }
/// docs
#[derive(Debug, Describe)]
pub struct A;
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "macro that only calls a trait",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Port { fn x(&self); }
macro_rules! go { ($e:expr) => { fn f(p: impl Port) { for i in 0..1 { p.x() } } } }
",
            ),
        ],
        reported: &["Port"],
    },
    Case {
        name: "trait impl for trait object only",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait A { fn a(&self); }
pub trait B { fn b(&self); }
impl A for dyn B { fn a(&self) {} }
",
            ),
        ],
        reported: &["B"],
    },
    Case {
        name: "trait named by the caller of a macro",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait Zero { fn z() -> Self; }
pub trait One { fn o() -> Self; }
macro_rules! int { ($n:ident, $m:ident for $($t:ty)*) => { $(impl $n for $t { fn $m() -> Self { 0 } })* } }
int!(Zero, z for u8 u16);
",
            ),
        ],
        reported: &["One"],
    },
    Case {
        name: "one trait per cfg branch",
        min: 1,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"#[cfg(unix)]
pub trait Port { fn x(&self); }
#[cfg(not(unix))]
pub trait Port: Send { fn x(&self); }
pub struct A;
impl Port for A { fn x(&self) {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "library types count one by one",
        min: 2,
        files: &[
            (
                "Cargo.toml",
                r#"[package]
name="p"
version="0.1.0"
edition="2021"
"#,
            ),
            (
                "src/lib.rs",
                r"pub trait One { fn x(&self); }
impl One for u8 { fn x(&self) {} }
pub trait Two { fn x(&self); }
impl Two for u8 { fn x(&self) {} }
impl Two for Vec<u8> { fn x(&self) {} }
",
            ),
        ],
        reported: &["One"],
    },
];
