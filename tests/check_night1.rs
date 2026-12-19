//! Night 1: languages, the tracked-projects registry, pins.
mod common;
use common::*;
use std::fs;

#[test]
fn night1_detect_and_names() {
    use univenv::lang::{Lang, detect, names};
    let d = temp_dir("n1lang");
    fs::write(d.join("package.json"), "{}").unwrap();
    assert_eq!(detect(&d), Some(Lang::Javascript));
    let n = names("My Study-App");
    assert_eq!((n.module.as_str(), n.package.as_str()), ("my_study_app", "my-study-app"));
}

#[test]
fn night1_adopt_tracks_and_pins() {
    let home = check_home("n1");
    let rs = temp_dir("n1rust");
    fake_rust_project(&rs);
    let js = temp_dir("n1js");
    fs::write(js.join("package.json"), "{\"name\": \"x\"}").unwrap();
    let (ok, out) = univenv(&home, &rs, &["adopt", "."]);
    assert!(ok && out.contains("tracking") && out.contains("(rust)"), "{out}");
    let (ok, out) = univenv(&home, &js, &["adopt", "."]);
    assert!(ok && out.contains("(javascript)"), "{out}");
    let (_, out) = univenv(&home, &rs, &["ls", "--tracked"]);
    assert!(out.contains("rust") && out.contains("javascript"), "{out}");
    assert!(univenv(&home, &rs, &["pin"]).0);
    let (_, out) = univenv(&home, &rs, &["ls", "--pins"]);
    assert!(out.contains("pinned") && !out.contains("javascript"), "{out}");
    assert!(univenv(&home, &rs, &["unpin"]).0);
    let other = temp_dir("n1other");
    let (ok, out) = univenv(&home, &other, &["pin"]);
    assert!(!ok && out.contains("not tracked"), "{out}");
    let (ok, _) = univenv(&home, &rs, &["forget", "."]);
    assert!(ok);
    assert!(!univenv(&home, &rs, &["ls", "--tracked"]).1.contains("rust"));
}
