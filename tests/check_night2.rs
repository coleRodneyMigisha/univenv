//! Night 2: dormancy for Rust (and the rules for JavaScript).
mod common;
use common::*;
use std::fs;

#[test]
fn night2_rules() {
    use univenv::dormant::{Action, Facts, decide};
    use univenv::lang::Lang;
    use univenv::tracked::Tracked;
    let t = Tracked { path: "/p".into(), lang: Lang::Javascript, pinned: false };
    let f = |idle, managed| Facts { idle_days: idle, removable: 10, pnpm_managed: managed };
    assert_eq!(decide(&t, &f(27, true), 25, 30), Some(Action::Warn { days_left: 3 }));
    assert_eq!(decide(&t, &f(31, true), 25, 30), Some(Action::Clean));
    assert!(matches!(decide(&t, &f(31, false), 25, 30), Some(Action::WarnOnly(_))));
}

#[test]
fn night2_gc_cleans_idle_rust_but_not_pinned() {
    let home = check_home("n2");
    let a = temp_dir("n2a");
    let b = temp_dir("n2b");
    for d in [&a, &b] {
        fake_rust_project(d);
        univenv(&home, d, &["adopt", "."]);
        age_all(d, 31);
    }
    univenv(&home, &b, &["pin"]);
    let (_, out) = univenv(&home, &a, &["gc", "--dry-run", "--quiet"]);
    assert!(out.contains("would clean") && a.join("target").exists(), "{out}");
    let (ok, out) = univenv(&home, &a, &["gc", "--quiet"]);
    assert!(ok && out.contains("cleaned"), "{out}");
    assert!(!a.join("target").exists(), "idle project's target/ should be gone");
    assert!(b.join("target/debug/fake").exists(), "pinned project must be left alone");
    let (_, out) = univenv(&home, &a, &["gc", "--quiet"]);
    assert!(out.contains("nothing dormant"), "{out}");
}

#[test]
fn night2_recent_work_counts() {
    let home = check_home("n2w");
    let a = temp_dir("n2w");
    fake_rust_project(&a);
    univenv(&home, &a, &["adopt", "."]);
    age_all(&a, 27);
    let (_, out) = univenv(&home, &a, &["gc", "--quiet"]);
    assert!(out.contains("warn:") && out.contains("in 3 days"), "{out}");
    fs::write(a.join("src/main.rs"), "fn main() { println!(\"hi\"); }\n").unwrap(); // you worked on it
    let (_, out) = univenv(&home, &a, &["gc", "--quiet"]);
    assert!(out.contains("nothing dormant"), "{out}");
}
