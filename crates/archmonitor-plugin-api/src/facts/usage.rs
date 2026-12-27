//! Which functions the code declares, and where it uses them.

use std::ops::Range;

/// The functions of some files, and every place that may use one. `no_unused_code`
/// compares the two.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsageFacts {
    pub declarations: Vec<FunctionDeclaration>,
    /// The uses in each file, with the index of the file.
    pub uses: Vec<(usize, Vec<NameUse>)>,
}

/// A function or method, with all that tells it apart from others of its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FunctionDeclaration {
    /// The full name of what is around it, such as `com.shop.Cart` or `shop::Cart`.
    pub owner: Option<String>,
    /// Whether the package of the file belongs before `owner`, because the code around the
    /// function does not name it.
    pub needs_package: bool,
    /// What stands between the owner and the name: `.` or `::`.
    pub separator: &'static str,
    pub name: String,
    /// The type of each parameter, as written. `None` if the language writes none.
    pub parameters: Option<Vec<String>>,
    /// The fewest and the most arguments of a call. `None` if any number may fit.
    pub arguments: Option<(u32, u32)>,
    /// Index of its file.
    pub file: usize,
    /// Where its name starts, in bytes.
    pub name_start: usize,
    /// Its bytes, with the body. A use in there keeps no function alive.
    pub range: Range<usize>,
    /// Whether only a test build compiles it, although its file also holds production
    /// code.
    pub in_test: bool,
    /// Whether something that is not in the code may call it, such as the runtime for
    /// `main` or a framework for a method with an annotation.
    pub is_entry_point: bool,
    /// Whether another type may have a function in place of this one without naming its type,
    /// as for a method of a Python protocol.
    pub is_open: bool,
    /// Whether a call on a value of a type outside the project may reach it: a type above
    /// its own is not in the project, or it is no member of a type.
    pub fits_outside_types: bool,
    /// The declarations that it overrides or implements, by index.
    pub overrides: Vec<usize>,
}

impl FunctionDeclaration {
    /// The owner and the name, such as `com.shop.Cart.total`.
    pub fn qualified_name(&self) -> String {
        match &self.owner {
            Some(owner) => format!("{owner}{}{}", self.separator, self.name),
            None => self.name.clone(),
        }
    }

    /// The full declaration, such as `com.shop.Cart.total(int)`.
    pub fn signature(&self) -> String {
        let name = self.qualified_name();
        match &self.parameters {
            Some(parameters) => format!("{name}({})", parameters.join(", ")),
            None => name,
        }
    }

    pub fn takes(&self, arguments: Option<u32>) -> bool {
        match (self.arguments, arguments) {
            (Some((fewest, most)), Some(given)) => (fewest..=most).contains(&given),
            _ => true,
        }
    }
}

/// A place that names something which may be a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameUse {
    /// Where the name starts, in bytes, and its length.
    pub start: u32,
    pub length: u32,
    /// The number of arguments, if this is a call.
    pub arguments: Option<u32>,
    pub target: UseTarget,
}

/// What a name stands for, as far as the source says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UseTarget {
    /// One of these declarations, by index.
    Declarations(Vec<u32>),
    /// Something that is not in the project, such as a method of a library.
    Outside,
    /// Nothing that needs the function: an import, which only says where it is.
    Mention,
    /// It may be any function with this name.
    #[default]
    Unknown,
}
