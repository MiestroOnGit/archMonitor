use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "pub struct Service;\nimpl Service { pub fn new<'a, S: Into<String>, P>(a: &'a str, b: Option<u32>, c: Vec<Cow<'a, str>>, d: impl Into<String>, e: S, f: P, g: [u8; 4], h: std::time::Duration, i: HashMap<&'a str, &'a [f64]>) -> Self where P: AsRef<str> { Service } }",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "pub struct Service;\nimpl Service { pub fn from_parts<S: Store, F: Fn(u32) -> bool>(a: Repo, b: &dyn Clock, c: Arc<Mutex<Bus>>, d: S, e: F, f: Vec<Box<dyn Handler>>, g: fn(u32), h: usize) -> Self { Service } }",
        collaborators: 7,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
pub enum Mode { On, Level(u32), Named { name: String } }
pub enum Backend { Memory(Store) }
pub struct Service;
impl Service { pub fn new<'a>(a: Mode, b: Option<Mode>, c: &'a Mode, d: Backend, e: Repo) -> Self { Service } }
"#,
        collaborators: 2,
    },
];
