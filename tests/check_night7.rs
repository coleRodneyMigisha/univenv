//! Night 7: the finished tool.
mod common;
use common::*;

#[test]
fn night7_everything_is_there() {
    let home = check_home("n7");
    let (ok, out) = univenv(&home, &home, &["--help"]);
    assert!(ok, "{out}");
    for cmd in ["start", "template", "pin", "unpin", "adopt", "gc", "restore", "stats", "doctor"] {
        assert!(out.contains(cmd), "`univenv {cmd}` missing from --help");
    }
    let (_, v) = univenv(&home, &home, &["--version"]);
    assert!(v.contains(" 2."), "version should be 2.x: {v}");
    let readme = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    let text = std::fs::read_to_string(&readme).expect("README.md in the project folder");
    for word in ["start", "template", "pnpm"] {
        assert!(text.contains(word), "README.md should explain {word}");
    }
}
