// Day 3 check: projects, sync through uv, the .pth link, scripts, the usage hook.
mod common;
use common::*;
use std::fs;

#[test]
fn day3_new_add_import_share() {
    let home = check_home("d3");
    let work = temp_dir("d3_work");
    let (ok, out) = univenv(&home, &work, &["new", "proj1", "--python", "3.14"]);
    assert!(ok, "{out}");
    let p1 = work.join("proj1");
    assert!(p1.join("univenv.toml").exists() && p1.join(".venv/pyvenv.cfg").exists());
    let (ok, out) = univenv(&home, &p1, &["add", "demo_a", "demo_b==1.0", "demo_cli"]);
    assert!(ok, "{out}");
    let lock = fs::read_to_string(p1.join("univenv.lock")).unwrap();
    assert!(lock.contains("demo-a") && lock.contains("demo-b") && lock.contains("\"1.0\""), "{lock}");
    let site = p1.join(".venv/lib/python3.14/site-packages");
    let pth = fs::read_to_string(site.join("_univenv.pth")).unwrap();
    assert!(pth.contains("store/demo-a/1.0/any") && pth.trim_end().ends_with("import _univenv_hook"), "{pth}");
    // the venv itself holds no package files
    assert!(!site.join("demo_a").exists());
    let py = p1.join(".venv/bin/python");
    let (ok, out) = run(&py, &["-c", "import demo_a, os; print(demo_a.GREETING, os.environ.get('DEMO_CLI_PTH_RAN'))"], &home);
    assert!(ok && out.contains("using demo_b 1.0") && out.contains("yes"), "{out}");
    let (ok, out) = run(&p1.join(".venv/bin/demo-cli"), &[], &home);
    assert!(ok && out.contains("demo-cli works"), "{out}");
    assert!(home.join("usage/demo-a==1.0==any").exists(), "the hook must record the import");

    // a second project with a different demo_b version: two pods side by side
    univenv(&home, &work, &["new", "proj2"]);
    let (ok, out) = univenv(&home, &work.join("proj2"), &["add", "demo_b==2.0"]);
    assert!(ok, "{out}");
    assert!(home.join("store/demo-b/1.0/any").is_dir() && home.join("store/demo-b/2.0/any").is_dir());
    let (_, why) = univenv(&home, &work, &["why", "demo-b"]);
    assert!(why.contains("1.0") && why.contains("2.0"), "{why}");
}

#[test]
fn day3_failed_add_changes_nothing_and_remove_works() {
    let home = check_home("d3b");
    let work = temp_dir("d3b_work");
    univenv(&home, &work, &["new", "p"]);
    let p = work.join("p");
    assert!(univenv(&home, &p, &["add", "demo_b"]).0);
    let before = fs::read_to_string(p.join("univenv.toml")).unwrap();
    let (ok, _) = univenv(&home, &p, &["add", "no_such_package_anywhere"]);
    assert!(!ok);
    assert_eq!(fs::read_to_string(p.join("univenv.toml")).unwrap(), before, "a failed add must restore univenv.toml");
    let (ok, out) = univenv(&home, &p, &["remove", "demo-b"]);
    assert!(ok, "{out}");
    assert!(!fs::read_to_string(p.join("univenv.lock")).unwrap().contains("demo-b"));
}

#[test]
fn day3_compiled_pods_are_per_python() {
    let home = check_home("d3c");
    let work = temp_dir("d3c_work");
    univenv(&home, &work, &["new", "p"]);
    let (ok, out) = univenv(&home, &work.join("p"), &["add", "demo_fast"]);
    assert!(ok, "{out}");
    assert!(home.join("store/demo-fast/1.0/py3.14").is_dir(), "a platform wheel must get a python-version tag");
}
