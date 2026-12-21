use serde::{Deserialize, Serialize};
use std::fmt;

/// Built-in and external language identifier, for example `java` or `typescript`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LanguageId(pub String);

impl LanguageId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn java() -> Self {
        Self::new("java")
    }
    pub fn typescript() -> Self {
        Self::new("typescript")
    }
    pub fn javascript() -> Self {
        Self::new("javascript")
    }
    pub fn python() -> Self {
        Self::new("python")
    }
    pub fn c() -> Self {
        Self::new("c")
    }
    pub fn cpp() -> Self {
        Self::new("cpp")
    }
    pub fn rust() -> Self {
        Self::new("rust")
    }
    pub fn csharp() -> Self {
        Self::new("csharp")
    }
    pub fn go() -> Self {
        Self::new("go")
    }
    pub fn kotlin() -> Self {
        Self::new("kotlin")
    }
    pub fn stub() -> Self {
        Self::new("stub")
    }
}

impl fmt::Display for LanguageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for LanguageId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Stable package identity: `{language}:{name}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PackageId(pub String);

impl PackageId {
    pub fn new(language: &LanguageId, name: &str) -> Self {
        Self(format!("{}:{}", language.as_str(), name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable type identity: `{language}:{file}:{qualified_name}:{line}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TypeId(pub String);

impl TypeId {
    pub fn new(language: &LanguageId, file: &str, qualified_name: &str, line: u32) -> Self {
        Self(format!(
            "{}:{}:{}:{}",
            language.as_str(),
            file,
            qualified_name,
            line
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
