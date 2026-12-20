//! Part 3, night 3: R projects through renv, univenv 2.2. These checks need no R: they build the
//! shape renv leaves behind (a library of links into a cache) by hand.
mod common;
use common::*;
use std::fs;
use std::os::unix::fs::symlink;

/// An R project made by univenv, with a fake installed package linked from univenv's renv cache.
fn r_project(home: &std::path::Path, tag: &str) -> std::path::PathBuf {
    let d = temp_dir(tag);
    let (ok, out) = univenv(home, &d, &["--lang", "r", "new", "."]);
    assert!(ok, "univenv --lang r new . failed: {out}");
    let pkg = home.join("renv-cache/pkg");
    fs::create_dir_all(&pkg).unwrap();
    fs::write(pkg.join("DESCRIPTION"), "Package: pkg\n").unwrap();
    fs::create_dir_all(d.join("renv/library")).unwrap();
    symlink(&pkg, d.join("renv/library/pkg")).unwrap();
    fs::create_dir_all(d.join("renv/library/renv")).unwrap();
    fs::write(d.join("renv/library/renv/DESCRIPTION"), "Package: renv\n").unwrap();
    d
}

/// 40 days without use: every file, folder and link.
fn forty_days_old(d: &std::path::Path) {
    for e in walk(d).into_iter().chain([d.to_path_buf()]) {
        let ok = std::process::Command::new("touch").args(["-h", "-d", "40 days ago"]).arg(&e).status().unwrap().success();
        assert!(ok);
    }
}

fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for e in fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() && !p.is_symlink() {
            v.extend(walk(&p));
        }
        v.push(p);
    }
    v
}

#[test]
fn night3_new_uses_univenvs_cache() {
    let home = check_home("p3n3");
    let d = temp_dir("p3n3_new");
    fs::write(d.join(".Rprofile"), "mine\n").unwrap();
    let (ok, out) = univenv(&home, &d, &["--lang", "r", "new", "."]);
    assert!(ok, "univenv --lang r new . failed: {out}");
    assert!(d.join("renv.lock").is_file(), "renv.lock marks an R project");
    let env = fs::read_to_string(d.join(".Renviron")).expect(".Renviron");
    assert!(env.contains("RENV_PATHS_CACHE") && env.contains("renv-cache"), ".Renviron points renv at univenv: {env}");
    assert_eq!(fs::read_to_string(d.join(".Rprofile")).unwrap(), "mine\n", "never overwrite the user's files");
    let (ok, out) = univenv(&home, &d, &["add", "R6"]);
    assert!(!ok && out.contains("renv::install"), "add in an R project says what to do instead: {out}");
}

#[test]
fn night3_idle_library_of_links_is_cleaned() {
    let home = check_home("p3n3g");
    let d = r_project(&home, "p3n3_gc");
    forty_days_old(&d);
    let (ok, out) = univenv(&home, &d, &["gc", "--quiet"]);
    assert!(ok && out.contains("cleaned:") && !d.join("renv/library/pkg").is_symlink(), "an idle R project loses its packages: {out}");
    assert!(d.join("renv/library/renv/DESCRIPTION").is_file(), "renv itself stays, so restore works offline");
    assert!(home.join("renv-cache/pkg/DESCRIPTION").is_file(), "the cache itself is never touched");
}

#[test]
fn night3_pinned_and_stats() {
    let home = check_home("p3n3p");
    let d = r_project(&home, "p3n3_pin");
    let (ok, out) = univenv(&home, &d, &["pin", "."]);
    assert!(ok, "pin: {out}");
    forty_days_old(&d);
    univenv(&home, &d, &["gc", "--quiet"]);
    assert!(d.join("renv/library/pkg").is_symlink(), "a pinned project is never cleaned");
    let (ok, out) = univenv(&home, &d, &["stats"]);
    assert!(ok && out.contains("renv cache"), "stats has an r line: {out}");
}

#[test]
fn night3_adopt_and_start_use_the_cache() {
    let home = check_home("p3n3a");
    let old = temp_dir("p3n3_old");
    fs::write(old.join("renv.lock"), "{}\n").unwrap();
    let (ok, out) = univenv(&home, &old, &["adopt", "."]);
    assert!(ok && fs::read_to_string(old.join(".Renviron")).unwrap_or_default().contains("renv-cache"), "adopt sets the cache: {out}");
    let own = temp_dir("p3n3_own");
    fs::write(own.join("renv.lock"), "{}\n").unwrap();
    fs::write(own.join(".Renviron"), "A=1\n").unwrap();
    let (ok, out) = univenv(&home, &own, &["adopt", "."]);
    assert!(ok && out.contains("RENV_PATHS_CACHE"), "adopt says what to add: {out}");
    assert_eq!(fs::read_to_string(own.join(".Renviron")).unwrap(), "A=1\n");
    let (ok, out) = univenv(&home, &old, &["template", "save", "r/mine"]);
    assert!(ok, "template save: {out}");
    fs::remove_file(home.join("templates/r/mine/.Renviron")).ok();
    let fresh = temp_dir("p3n3_start");
    let (ok, out) = univenv(&home, &fresh, &["start", "--template", "r/mine"]);
    assert!(ok && fresh.join(".Renviron").is_file(), "start sets the cache: {out}");
}

#[test]
fn night3_ls_counts_links_and_restore_needs_a_lock() {
    let home = check_home("p3n3l");
    let d = r_project(&home, "p3n3_ls");
    let (ok, out) = univenv(&home, &d, &["ls", "--tracked"]);
    let line = out.lines().find(|l| l.contains("p3n3_ls")).unwrap_or_default();
    assert!(ok && !line.contains(" 0 B"), "a library of links has a size: {out}");
    fs::remove_file(d.join("renv.lock")).unwrap();
    fs::write(d.join("DESCRIPTION"), "Package: x\n").unwrap();
    let (ok, out) = univenv(&home, &d, &["restore"]);
    assert!(!ok && out.contains("renv::snapshot"), "restore without a lock says what to do: {out}");
}

#[test]
fn night3_version_and_readme() {
    let home = check_home("p3n3v");
    let (_, v) = univenv(&home, &home, &["--version"]);
    assert!(v.contains(" 2.2"), "version should be 2.2.x: {v}");
    let readme = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    let text = fs::read_to_string(&readme).expect("README.md");
    assert!(text.contains("renv") && text.contains(".Renviron"), "README.md should explain R (renv, .Renviron)");
}
