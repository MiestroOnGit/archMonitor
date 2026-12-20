mod english;

pub use english::English;

pub trait Greeter {
    fn greet(&self) -> String;
}
