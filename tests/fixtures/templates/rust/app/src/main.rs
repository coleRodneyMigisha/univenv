//! Command-line entry point. Prints a greeting using the library.
//! Run with: cargo run -- <name>

use {{module}}::greet;

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "world".to_string());
    println!("{}", greet(&name));
}
