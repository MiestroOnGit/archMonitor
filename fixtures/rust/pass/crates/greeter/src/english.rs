use crate::Greeter;

pub struct English {
    prefix: String,
}

impl English {
    pub fn new(prefix: String) -> Self {
        Self { prefix }
    }

    pub fn from_prefix(prefix: String) -> Self {
        Self::new(prefix)
    }
}

impl Greeter for English {
    fn greet(&self) -> String {
        format!("{}world", self.prefix)
    }
}
