//! Core logic for {{name}}. Keep pure functions here so they are easy to test.

/// Return a greeting for `name`.
pub fn greet(name: &str) -> String {
    format!("Hello, {}!", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greet_says_hello() {
        assert_eq!(greet("Ada"), "Hello, Ada!");
    }
}
