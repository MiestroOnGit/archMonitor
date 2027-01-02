//! The reason for a lookup is independent of the shape of its answer.
use crate::Site;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinkUse {
    Import,
    Type,
    TypeReference,
    Injection,
    Implementation,
    Test,
    Alias,
    Usage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinkQuestion {
    Definition,
    Declarations,
    Module,
    Implementations,
}

#[derive(Clone, Copy)]
pub struct LinkRequest<'a> {
    /// Where the check needs this fact, even when an alias points into another file.
    pub origin: &'a Site,
    pub token: &'a Site,
    pub consumer: LinkUse,
    pub question: LinkQuestion,
    pub local: bool,
}

impl<'a> LinkRequest<'a> {
    pub fn new(token: &'a Site, consumer: LinkUse, question: LinkQuestion, local: bool) -> Self {
        Self {
            origin: token,
            token,
            consumer,
            question,
            local,
        }
    }
}

#[derive(Default)]
pub struct Candidates {
    pub sites: Vec<Site>,
    pub module: Option<PathBuf>,
}

impl Candidates {
    pub fn unique(self) -> Option<Site> {
        if self.sites.len() == 1 {
            self.sites.into_iter().next()
        } else {
            None
        }
    }
}
