//! Night 3: JavaScript through pnpm and univenv's store.
mod common;
use common::*;
use std::fs;

#[test]
fn night3_pnpm_arguments() {
    let home = univenv::home::Home { root: "/u".into() };
    let args = univenv::jsproj::pnpm_args(&home, &["install"], false);
    assert!(args.windows(2).any(|w| w == ["--store-dir", "/u/pnpm-store"]) && args.contains(&"--offline".to_string()));
}

#[test]
fn night3_new_add_remove_offline() {
    let home = check_home("n3");
    let dir = temp_dir("n3proj");
    let (ok, out) = univenv(&home, &dir, &["--lang", "javascript", "new", "."]);
    assert!(ok && dir.join("package.json").exists(), "{out}");
    let pkg = npm_fixture("uvfix-hello");
    let (ok, out) = univenv(&home, &dir, &["add", pkg.to_str().unwrap()]);
    assert!(ok, "{out}");
    let o = std::process::Command::new("node").arg("-e").arg("console.log(require('uvfix-hello')('night 3'))")
        .current_dir(&dir).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "hello night 3\n");
    assert!(home.join("pnpm-store").is_dir(), "packages must go to univenv's store");
    assert!(univenv(&home, &dir, &["remove", "uvfix-hello"]).0);
    assert!(!fs::read_to_string(dir.join("package.json")).unwrap().contains("uvfix-hello"));
    let (_, out) = univenv(&home, &dir, &["stats"]);
    assert!(out.contains("javascript 1 project"), "{out}");
    let (ok, out) = univenv(&home, &dir, &["doctor"]);
    assert!(ok, "{out}");
}

#[test]
fn night3_rust_has_no_packages_for_univenv() {
    let home = check_home("n3r");
    let rs = temp_dir("n3rust");
    fake_rust_project(&rs);
    let (ok, out) = univenv(&home, &rs, &["add", "serde"]);
    assert!(!ok && out.contains("cargo add"), "{out}");
}
