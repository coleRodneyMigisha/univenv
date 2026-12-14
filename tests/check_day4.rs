// Day 4 check: dormant pods - warn, archive, the missing-pod warning, restore, purge, the timer.
mod common;
use common::*;
use std::fs;

fn make_old(home: &std::path::Path, key: &str, days: u64) {
    age(&home.join("usage").join(key), days);
    let parts: Vec<&str> = key.split("==").collect();
    let manifest = home.join("store").join(parts[0]).join(parts[1]).join(parts[2]).join("univenv-pod.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    let old = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - days * 86_400;
    let text: String = text.lines().map(|l| if l.starts_with("created") { format!("created = {old}") } else { l.to_string() })
        .collect::<Vec<_>>().join("\n");
    fs::write(&manifest, text + "\n").unwrap();
}

#[test]
fn day4_gc_archive_restore_purge() {
    let home = check_home("d4");
    let work = temp_dir("d4_work");
    univenv(&home, &work, &["new", "p"]);
    let p = work.join("p");
    assert!(univenv(&home, &p, &["add", "demo_a", "demo_b==1.0"]).0);
    make_old(&home, "demo-a==1.0==any", 26);
    make_old(&home, "demo-b==1.0==any", 31);
    let (ok, out) = univenv(&home, &p, &["gc", "--dry-run", "--quiet"]);
    assert!(ok && out.contains("warn: demo-a") && out.contains("would archive: demo-b"), "{out}");
    assert!(home.join("store/demo-b/1.0/any").is_dir(), "dry run must not archive");
    let (ok, out) = univenv(&home, &p, &["gc", "--quiet"]);
    assert!(ok && out.contains("archived: demo-b"), "{out}");
    assert!(home.join("archive/demo-b==1.0==any.tar.gz").exists() && !home.join("store/demo-b").exists());
    let (_, out) = run(&p.join(".venv/bin/python"), &["-c", "import demo_a"], &home);
    assert!(out.contains("univenv restore"), "Python must explain how to get the pod back: {out}");
    let (ok, out) = univenv(&home, &p, &["restore"]);
    assert!(ok && out.contains("restored demo-b==1.0==any"), "{out}");
    let (ok, out) = run(&p.join(".venv/bin/python"), &["-c", "import demo_a; print(demo_a.GREETING)"], &home);
    assert!(ok && out.contains("demo_b 1.0"), "{out}");
    make_old(&home, "demo-b==1.0==any", 40);
    assert!(univenv(&home, &p, &["gc", "--quiet"]).0);
    let (ok, out) = univenv(&home, &p, &["purge", "--older-than-days", "0"]);
    assert!(ok && out.contains("purged 1"), "{out}");
}

#[test]
fn day4_timer_files() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/systemd");
    let timer = fs::read_to_string(format!("{dir}/univenv-gc.timer")).expect("systemd/univenv-gc.timer");
    let service = fs::read_to_string(format!("{dir}/univenv-gc.service")).expect("systemd/univenv-gc.service");
    assert!(timer.contains("OnCalendar=daily") && timer.contains("Persistent=true"));
    assert!(service.contains("Type=oneshot") && service.contains("univenv gc"));
}
