use greeter::{English, Greeter};

fn main() {
    let greeter = English::new("hello ".to_string());
    let _ = greeter.greet();
}
