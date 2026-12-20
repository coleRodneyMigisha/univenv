//! Night 4: converting npm projects, cleaning and restoring JavaScript.
mod common;
use common::*;
use std::fs;
use std::process::Command;

fn npm_project(tag: &str) -> std::path::PathBuf {
    let d = temp_dir(tag);
    fs::write(d.join("package.json"), "{\"name\": \"old\", \"version\": \"1.0.0\", \"private\": true}").unwrap();
    let o = Command::new("npm").args(["install", "--offline", "--no-audit", "--no-fund", npm_fixture("uvfix-shout").to_str().unwrap()])
        .current_dir(&d).output().unwrap();
    assert!(o.status.success(), "npm: {}", String::from_utf8_lossy(&o.stderr));
    d
}

fn node(dir: &std::path::Path, js: &str) -> String {
    String::from_utf8_lossy(&Command::new("node").arg("-e").arg(js).current_dir(dir).output().unwrap().stdout).to_string()
}

#[test]
fn night4_convert_keeps_working() {
    let home = check_home("n4");
    let d = npm_project("n4conv");
    let (_, out) = univenv(&home, &d, &["adopt", "."]);
    assert!(out.contains("npm project") && out.contains("--convert"), "plain adopt explains the npm case: {out}");
    let (ok, out) = univenv(&home, &d, &["adopt", ".", "--convert"]);
    assert!(ok && out.contains("converted"), "{out}");
    assert!(d.join("pnpm-lock.yaml").exists() && !d.join("node_modules.univenv-backup").exists());
    assert_eq!(node(&d, "console.log(require('uvfix-shout')('ok'))"), "OK!\n");
}

#[test]
fn night4_failed_convert_rolls_back() {
    let home = check_home("n4f");
    let d = npm_project("n4fail");
    let out = Command::new(env!("CARGO_BIN_EXE_univenv")).args(["adopt", ".", "--convert"])
        .current_dir(&d).env("UNIVENV_HOME", &home).env("UNIVENV_PNPM", "/bin/false").output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("back as it was"));
    assert_eq!(node(&d, "console.log(require('uvfix-shout')('still'))"), "STILL!\n");
    assert!(!d.join("pnpm-lock.yaml").exists());
}

#[test]
fn night4_clean_and_restore_offline() {
    let home = check_home("n4c");
    let d = npm_project("n4clean");
    assert!(univenv(&home, &d, &["adopt", ".", "--convert"]).0);
    age_all(&d, 31);
    let (_, out) = univenv(&home, &d, &["gc", "--quiet"]);
    assert!(out.contains("cleaned") && !d.join("node_modules").exists(), "{out}");
    let (ok, out) = univenv(&home, &d, &["restore"]);
    assert!(ok && out.contains("restored"), "{out}");
    assert_eq!(node(&d, "console.log(require('uvfix-shout')('back'))"), "BACK!\n");
}
