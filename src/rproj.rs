//! R projects, through renv. renv already shares packages: its cache keeps each package version
//! once and the project's `renv/library` only links to it. univenv points that cache at
//! `~/univenv/renv-cache` (RENV_PATHS_CACHE) so R lives in the same store as everything else, and
//! removes an idle project's `renv/library`; `renv::restore()` recreates it from the cache, offline.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;
use std::process::Command;
use walkdir::WalkDir;

use crate::home::Home;

/// An empty-but-valid renv.lock, which also marks the folder as an R project.
const EMPTY_LOCK: &str = "{\n  \"R\": {\n    \"Version\": \"4.5.0\",\n    \"Repositories\": [\n      {\n        \"Name\": \"CRAN\",\n        \"URL\": \"https://cloud.r-project.org\"\n      }\n    ]\n  },\n  \"Packages\": {}\n}\n";

/// R exits successfully even when the project's renv failed to load, and would then "restore" your
/// personal library. renv sets RENV_PROJECT once it has loaded a project, so insist on that.
const RESTORE: &str = "if (file.exists('renv/activate.R') && !nzchar(Sys.getenv('RENV_PROJECT'))) \
                       stop('renv did not load this project'); renv::restore(prompt = FALSE)";

pub fn cache_dir(home: &Home) -> std::path::PathBuf {
    home.root.join("renv-cache")
}

pub fn new_project(home: &Home, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let lock = dir.join("renv.lock");
    if lock.exists() {
        bail!("{} already exists", lock.display());
    }
    fs::write(&lock, EMPTY_LOCK)?;
    use_cache(home, dir)?;
    Ok(())
}

/// Point this project's R at univenv's cache. R reads `.Renviron` at startup, so a plain
/// `renv::init()` or `renv::install()` uses it too. Returns false if the project already has a
/// `.Renviron` that does not set the cache: that file is the user's to edit.
pub fn use_cache(home: &Home, dir: &Path) -> Result<bool> {
    let env = dir.join(".Renviron");
    write_if_absent(&env, &format!("RENV_PATHS_CACHE=\"{}\"\n", cache_dir(home).display()))?;
    Ok(fs::read_to_string(&env).unwrap_or_default().contains("RENV_PATHS_CACHE"))
}

/// Never overwrite a file the user already has.
fn write_if_absent(path: &Path, text: &str) -> Result<()> {
    if path.symlink_metadata().is_err() {
        fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(())
}

/// `renv/library`, but only if it really is this project's own folder: if it, or `renv`, is a link to somewhere else, this is a path that does not exist, and nothing gets cleaned.
fn library(dir: &Path) -> std::path::PathBuf {
    let lib = dir.join("renv/library");
    match (lib.canonicalize(), dir.canonicalize()) {
        (Ok(real), Ok(root)) if real == root.join("renv/library") => lib,
        _ => std::path::PathBuf::new(),
    }
}

/// What `gc` may remove from `renv/library`: every file and link, except renv's own package.
/// Without that package renv would have to download itself before it could restore anything.
fn removable(dir: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    WalkDir::new(library(dir))
        .into_iter()
        .filter_entry(|e| !(e.file_name() == "renv" && e.path().join("DESCRIPTION").is_file()))
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_type().is_dir())
}

/// Bytes `gc` would free. The library is mostly symlinks into the cache, so links count too
/// (as the size of the link): counting only files would call a linked library empty.
pub fn library_size(dir: &Path) -> u64 {
    removable(dir).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Empty the library (links only; the packages stay in the cache); returns the bytes freed.
pub fn clean(dir: &Path) -> Result<u64> {
    let size = library_size(dir);
    for e in removable(dir) {
        fs::remove_file(e.path()).with_context(|| format!("cannot remove {}", e.path().display()))?;
    }
    // Folders left empty go too, deepest first; `remove_dir` refuses any that still hold something.
    for e in WalkDir::new(library(dir)).contents_first(true).into_iter().filter_map(|e| e.ok()) {
        if e.file_type().is_dir() {
            let _ = fs::remove_dir(e.path());
        }
    }
    Ok(size)
}

/// `renv::restore()` in `dir`, with renv's cache in univenv's store.
pub fn restore(home: &Home, dir: &Path) -> Result<()> {
    if !dir.join("renv.lock").is_file() {
        bail!("no renv.lock in {}: run renv::snapshot() in R first", dir.display());
    }
    let status = Command::new("Rscript")
        .args(["-e", RESTORE])
        .env("RENV_PATHS_CACHE", cache_dir(home))
        .current_dir(dir)
        .status()
        .context("cannot run Rscript (is R installed?)")?;
    if !status.success() {
        bail!("renv::restore failed in {}", dir.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    #[test]
    fn new_then_detect_and_clean() {
        let d = temp_dir("rproj");
        let home = Home { root: d.join("home") };
        new_project(&home, &d).unwrap();
        assert!(fs::read_to_string(d.join(".Renviron")).unwrap().contains("renv-cache"));
        assert_eq!(crate::lang::detect(&d), Some(crate::lang::Lang::R));
        assert!(new_project(&home, &d).is_err());
        fs::create_dir_all(d.join("renv/library/x")).unwrap();
        fs::write(d.join("renv/library/x/f"), "abc").unwrap();
        assert_eq!(clean(&d).unwrap(), 3);
        assert!(!d.join("renv/library").exists());
        // A library made only of links is still something to clean, and cleaning keeps the target.
        fs::create_dir_all(d.join("cache/pkg")).unwrap();
        fs::write(d.join("cache/pkg/f"), "abc").unwrap();
        fs::create_dir_all(d.join("renv/library")).unwrap();
        std::os::unix::fs::symlink(d.join("cache/pkg"), d.join("renv/library/pkg")).unwrap();
        assert!(clean(&d).unwrap() > 0);
        assert!(!d.join("renv/library").exists() && d.join("cache/pkg/f").exists());
        // renv's own package stays, and then there is nothing left to clean.
        fs::create_dir_all(d.join("renv/library/arch/renv")).unwrap();
        fs::write(d.join("renv/library/arch/renv/DESCRIPTION"), "Package: renv\n").unwrap();
        fs::write(d.join("renv/library/arch/other"), "abc").unwrap();
        assert_eq!(clean(&d).unwrap(), 3);
        assert!(d.join("renv/library/arch/renv/DESCRIPTION").is_file() && !d.join("renv/library/arch/other").exists());
        assert_eq!(library_size(&d), 0);
    }
}
