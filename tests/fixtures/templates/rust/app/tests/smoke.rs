// Smoke test: calls the library the same way another crate would.
use {{module}}::greet;

#[test]
fn greet_works_from_outside_the_crate() {
    assert_eq!(greet("World"), "Hello, World!");
}
