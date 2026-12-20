//! JavaScript and Rust projects that univenv watches for dormancy.
//!
//! Python projects are tracked per package (pods, in projects.toml). For JavaScript and Rust the
//! unit is the whole project: when it has not been used for 30 days, its node_modules or its
//! target/ folder is removed, because both can be rebuilt offline (pnpm's store, cargo's registry).
//! "Used" = the newest of: a change to one of the project's own files, a build, an install.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

use crate::home::{Home, write_atomic};
use crate::lang::Lang;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    pub path: PathBuf,
    pub lang: Lang,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TrackedFile {
    #[serde(default)]
    project: Vec<Tracked>,
}

fn file(home: &Home) -> PathBuf {
    home.root.join("tracked.toml")
}

pub fn list(home: &Home) -> Result<Vec<Tracked>> {
    let p = file(home);
    if !p.exists() {
        return Ok(Vec::new());
    }
    let f: TrackedFile = toml::from_str(&fs::read_to_string(&p)?).with_context(|| format!("bad TOML in {}", p.display()))?;
    Ok(f.project)
}

fn save(home: &Home, mut all: Vec<Tracked>) -> Result<()> {
    all.sort_by(|a, b| a.path.cmp(&b.path));
    write_atomic(&file(home), &toml::to_string(&TrackedFile { project: all })?)
}

/// Start tracking a project (keeps its pin if it was already tracked).
pub fn track(home: &Home, path: &Path, lang: Lang) -> Result<()> {
    home.init()?; // a JavaScript- or Rust-only user may never have run `univenv init`
    let mut all = list(home)?;
    let pinned = all.iter().any(|t| t.path == path && t.pinned);
    all.retain(|t| t.path != path);
    all.push(Tracked { path: path.to_path_buf(), lang, pinned });
    save(home, all)
}

pub fn untrack(home: &Home, path: &Path) -> Result<bool> {
    let mut all = list(home)?;
    let before = all.len();
    all.retain(|t| t.path != path);
    let changed = all.len() != before;
    save(home, all)?;
    Ok(changed)
}

/// Pin (never clean) or unpin a tracked project. Returns false if it is not tracked.
pub fn set_pinned(home: &Home, path: &Path, pinned: bool) -> Result<bool> {
    let mut all = list(home)?;
    let Some(t) = all.iter_mut().find(|t| t.path == path) else { return Ok(false) };
    t.pinned = pinned;
    save(home, all)?;
    Ok(true)
}

/// Folders that are never "the project's own files": dependencies, build output, caches.
pub const NOT_OWN: &[&str] = &[
    ".git", "node_modules", "target", ".venv", "venv", "__pycache__", ".pytest_cache", ".ruff_cache",
    ".mypy_cache", "dist", "build", ".next", "out", ".turbo", ".cache",
];

fn mtime(p: &Path) -> Option<i64> {
    let t = fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// Unix time of the newest change to one of the project's own files.
pub fn last_own_change(dir: &Path) -> i64 {
    WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !NOT_OWN.contains(&e.file_name().to_string_lossy().as_ref()))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| mtime(e.path()))
        .max()
        .unwrap_or(0)
}

/// Unix time of the last build or install, from the files the tools touch every time:
/// cargo rewrites target/<profile>/.cargo-lock on every build; pnpm rewrites
/// node_modules/.modules.yaml on every install.
pub fn last_build(dir: &Path, lang: Lang) -> i64 {
    match lang {
        Lang::Rust => fs::read_dir(dir.join("target"))
            .map(|rd| rd.flatten().filter_map(|e| mtime(&e.path().join(".cargo-lock"))).max().unwrap_or(0))
            .unwrap_or(0),
        Lang::Javascript => mtime(&dir.join("node_modules/.modules.yaml")).unwrap_or(0),
        // javac rewrites out/classes on every build (univenv run, univenv test, build.sh).
        Lang::Java => mtime(&dir.join("out/classes")).unwrap_or(0),
        Lang::R => mtime(&dir.join("renv/library")).unwrap_or(0),
        Lang::Python => 0,
    }
}

pub fn last_used(t: &Tracked) -> i64 {
    last_own_change(&t.path).max(last_build(&t.path, t.lang))
}

/// Total size of the files under `p` (0 if it does not exist). Hard-linked files count once per link.
pub fn dir_size(p: &Path) -> u64 {
    WalkDir::new(p).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;
    use std::time::{Duration, SystemTime};

    fn age(p: &Path, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86_400);
        fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn registry_and_pins() {
        let home = Home { root: temp_dir("tracked") };
        track(&home, Path::new("/p/b"), Lang::Rust).unwrap();
        track(&home, Path::new("/p/a"), Lang::Javascript).unwrap();
        assert!(set_pinned(&home, Path::new("/p/a"), true).unwrap());
        track(&home, Path::new("/p/a"), Lang::Javascript).unwrap(); // tracking again keeps the pin
        let all = list(&home).unwrap();
        assert_eq!(all.iter().map(|t| t.path.to_str().unwrap()).collect::<Vec<_>>(), vec!["/p/a", "/p/b"]);
        assert!(all[0].pinned && !all[1].pinned);
        assert!(!set_pinned(&home, Path::new("/p/zzz"), true).unwrap());
        assert!(untrack(&home, Path::new("/p/b")).unwrap());
        assert_eq!(list(&home).unwrap().len(), 1);
    }

    #[test]
    fn activity_ignores_dependencies_but_counts_builds() {
        let d = temp_dir("activity");
        fs::create_dir_all(d.join("src")).unwrap();
        fs::create_dir_all(d.join("target/debug")).unwrap();
        fs::write(d.join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(d.join("target/debug/big"), "x").unwrap();
        fs::write(d.join("target/debug/.cargo-lock"), "").unwrap();
        age(&d.join("src/main.rs"), 40);
        age(&d.join("target/debug/.cargo-lock"), 40);
        // A fresh file inside target/ is not "your own" change: still 40 days idle.
        let t = Tracked { path: d.clone(), lang: Lang::Rust, pinned: false };
        let idle = (crate::home::unix_now() - last_used(&t)) / 86_400;
        assert_eq!(idle, 40);
        // A build (cargo touches .cargo-lock) counts as use.
        age(&d.join("target/debug/.cargo-lock"), 3);
        assert_eq!((crate::home::unix_now() - last_used(&t)) / 86_400, 3);
        assert_eq!(dir_size(&d.join("target")), 1);
    }
}
