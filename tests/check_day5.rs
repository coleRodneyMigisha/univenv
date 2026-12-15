// Day 5 check: adopting a normal venv, the rollback, doctor --verify, stats.
mod common;
use common::*;
use std::fs;
use std::process::Command;

fn normal_venv(dir: &std::path::Path) {
    let ok = Command::new("uv").args(["venv", "-q", "--offline", "--python", "3.14"]).arg(dir).status().unwrap().success();
    assert!(ok, "uv venv failed");
    let ok = Command::new("uv").args(["pip", "install", "-q", "--offline", "--no-index", "--find-links"]).arg(wheels())
        .arg("--python").arg(dir.join("bin/python")).args(["demo_a", "demo_b==1.0", "demo_cli"]).status().unwrap().success();
    assert!(ok, "uv pip install failed");
}

#[test]
fn day5_adopt_in_place() {
    let home = check_home("d5");
    let work = temp_dir("d5_work");
    let venv = work.join("oldvenv");
    normal_venv(&venv);
    let site = venv.join("lib/python3.14/site-packages");
    assert!(site.join("demo_a/__init__.py").exists());
    let (ok, out) = univenv(&home, &work, &["adopt", "oldvenv", "--dry-run"]);
    assert!(ok && out.contains("would free"), "{out}");
    assert!(site.join("demo_a/__init__.py").exists(), "dry run must change nothing");
    let (ok, out) = univenv(&home, &work, &["adopt", "oldvenv"]);
    assert!(ok && out.contains("freed"), "{out}");
    assert!(!site.join("demo_a").exists(), "the venv's own copy is gone");
    let (ok, out) = run(&venv.join("bin/python"), &["-c", "import demo_a; print(demo_a.GREETING)"], &home);
    assert!(ok && out.contains("demo_b 1.0"), "{out}");
    let (ok, out) = run(&venv.join("bin/demo-cli"), &[], &home);
    assert!(ok && out.contains("demo-cli works"), "{out}");
    assert!(venv.join("univenv.toml").exists() && venv.join("univenv.lock").exists());
    let (ok, out) = univenv(&home, &work, &["doctor", "--verify"]);
    assert!(ok && out.contains("all good"), "{out}");
    fs::write(home.join("store/demo-b/1.0/any/demo_b/__init__.py"), "VERSION = 'tampered'\n").unwrap();
    let (ok, out) = univenv(&home, &work, &["doctor", "--verify"]);
    assert!(!ok && out.contains("changed"), "{out}");
    let (ok, out) = univenv(&home, &work, &["stats"]);
    assert!(ok && out.contains("pods"), "{out}");
}

#[test]
fn day5_adopt_rolls_back() {
    let home = check_home("d5b");
    let work = temp_dir("d5b_work");
    let venv = work.join("v");
    let ok = Command::new("uv").args(["venv", "-q", "--offline", "--python", "3.14"]).arg(&venv).status().unwrap().success();
    assert!(ok);
    // a package whose RECORD forgot one of its files: it imports now, but would not from a pod
    let site = venv.join("lib/python3.14/site-packages");
    fake_dist(&site, "sneaky", "1.0", "py3-none-any", &[("sneaky/__init__.py", "from . import extra\n")]);
    fs::write(site.join("sneaky/extra.py"), "X = 1\n").unwrap();
    let (ok, out) = univenv(&home, &work, &["adopt", "v"]);
    assert!(!ok && out.contains("undone"), "{out}");
    let (ok, out) = run(&venv.join("bin/python"), &["-c", "import sneaky"], &home);
    assert!(ok, "after a rollback the venv must work exactly as before: {out}");
    assert!(!site.join("_univenv.pth").exists() && !venv.join(".univenv-backup").exists());
}
