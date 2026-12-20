//! Part 3, night 1: Java projects: jars.toml, Coursier, the jar store, lib/ and jars.lock.
mod common;
use common::*;
use std::fs;

#[test]
fn night1_new_add_lock_and_share() {
    let home = java_home("p3n1");
    let a = temp_dir("p3n1_a");
    let (ok, out) = univenv(&home, &a, &["--lang", "java", "new", "."]);
    assert!(ok && a.join("jars.toml").is_file(), "--lang java new . must write jars.toml: {out}");
    let (ok, out) = univenv(&home, &a, &["add", TOMLJ]);
    assert!(ok, "univenv add {TOMLJ} (offline) failed: {out}");
    let (ok, out) = univenv(&home, &a, &["add", "--test", JUNIT]);
    assert!(ok, "univenv add --test failed: {out}");

    let toml = fs::read_to_string(a.join("jars.toml")).unwrap();
    assert!(toml.contains("[deps]") && toml.contains("\"org.tomlj:tomlj\" = \"2.2.0\""), "jars.toml:\n{toml}");
    assert!(toml.contains("[test]") && toml.contains("junit-platform-console-standalone"), "jars.toml:\n{toml}");
    let lock = fs::read_to_string(a.join("jars.lock")).expect("univenv writes jars.lock");
    assert!(lock.contains("scope = \"main\"") && lock.contains("scope = \"test\"") && lock.contains("sha256 = "), "jars.lock:\n{lock}");

    let lib = a.join("lib/tomlj-2.2.0.jar");
    let stored = home.join("jars/org.tomlj/tomlj/2.2.0/tomlj-2.2.0.jar");
    assert_eq!(inode(&lib), inode(&stored), "lib/ must hold a hard link into the store, not a copy");

    // A second project uses the same bytes.
    let b = temp_dir("p3n1_b");
    univenv(&home, &b, &["--lang", "java", "new", "."]);
    let (ok, out) = univenv(&home, &b, &["add", TOMLJ]);
    assert!(ok, "{out}");
    assert_eq!(inode(&b.join("lib/tomlj-2.2.0.jar")), inode(&stored), "two projects, one copy on disk");
}

#[test]
fn night1_offline_failure_changes_nothing_and_sync_restores() {
    let home = java_home("p3n1f");
    let d = temp_dir("p3n1_f");
    univenv(&home, &d, &["--lang", "java", "new", "."]);
    univenv(&home, &d, &["add", TOMLJ]);
    let before = fs::read_to_string(d.join("jars.toml")).unwrap();
    let (ok, out) = univenv(&home, &d, &["add", "com.google.code.gson:gson:2.11.0"]);
    assert!(!ok && out.contains("--online"), "a library not in the offline cache must fail and say --online: {out}");
    assert_eq!(fs::read_to_string(d.join("jars.toml")).unwrap(), before, "a failed add must leave jars.toml as it was");
    let (ok, _) = univenv(&home, &d, &["add", "gson"]);
    assert!(!ok, "\"gson\" is not group:artifact:version");

    fs::remove_dir_all(d.join("lib")).unwrap();
    let (ok, out) = univenv(&home, &d, &["sync"]);
    assert!(ok && d.join("lib/tomlj-2.2.0.jar").is_file(), "sync must rebuild lib/ from jars.lock: {out}");

    let (ok, out) = univenv(&home, &d, &["remove", "tomlj"]);
    assert!(ok && !d.join("lib/tomlj-2.2.0.jar").exists(), "remove takes the jar out of lib/: {out}");
}
