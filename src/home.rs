//! ~/univenv: where everything lives, the settings, and the list of projects
//! 
//! ~/univenv/
//!     store / <name>/<version>/<tag>/     - one "pod" per package version (the shared packages)
//!     archive / <name>==<version>==<tag>.tar.gz      - pods removed for being dormant, kept compressed
//!     usage / <name>==<version>==<tag>      - empty marker files; their modification time time = last import
//!     config.toml         - settings (optional)
//!     projects.toml       - every project that uses univenv
//! 
//! there is no database: the folders and small TOML files ARE the state


use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // warn about a pod after this many days without an import
    pub warn_days: u64,
    // archive (compress and remove) a pod after this many days without an import
    pub archive_days: u64,
    // extra arguments for `uv pip install`, e.g. ["--no-index", "--find-links", "/some/wheels"]
    pub uv_args: Vec<String>
}

impl Default for Config {
    fn default() -> Config {
        Config { warn_days: 25, archive_days:30, uv_args: Vec::new() }
    }
}


#[derive(Debug, Default, Serialize, Deserialize)]
struct Registry {
    #[serde(default)]
    projects: Vec<PathBuf>
}

// the univenv home folder and everything derived from it
#[derive(Debug, Clone)]
pub struct Home {
    pub root: PathBuf
}


impl Home {
    // $UNIVENV_HOME if set (tests use this), otherwise ~/univenv
    pub fn locate() -> Home {
        let root = match std::env::var_os("UNIVENV_HOME") {
            Some(v) if !v.is_empty() => PathBuf::from(v), _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("univenv")
        };
        // venvs and pnpm are told where the store is: that must not depend on the current folder
        Home { root: std::path::absolute(&root).unwrap_or(root) }
    }

    /// one univenv at a time may change things; held until the returned file is dropped
    pub fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(&self.root)?;
        let p = self.root.join(".lock");
        let f = fs::File::options().create(true).append(true).open(&p).with_context(|| format!("cannot open {}", p.display()))?;
        if f.try_lock().is_err() {
            eprintln!("waiting for another univenv to finish...");
            f.lock()?;
        }
        Ok(f)
    }

    pub fn store(&self) -> PathBuf {
        self.root.join("store")
    }
    pub fn archive(&self) -> PathBuf {
        self.root.join("archive")
    }
    pub fn usage(&self) -> PathBuf {
        self.root.join("usage")
    }
    // where half-built pods are assembled before being moved into the store in one step
    pub fn incoming(&self) -> PathBuf {
        self.root.join("store").join(".incoming")
    }

    // create the folders (safe to run again)
    pub fn init(&self) -> Result<()> {
        for d in [self.store(), self.archive(), self.usage(), self.incoming()] {
            fs::create_dir_all(&d).with_context(|| format!("cannot create {}", d.display()))?;
        }
        Ok(())
    }

    pub fn is_initialized(&self) -> bool {
        self.store().is_dir()
    }

    // read config.toml, or the defaults if there is none
    pub fn config(&self) -> Result<Config> {
        let p = self.root.join("config.toml");
        if !p.exists() {
            return Ok(Config::default());
        }
        let cfg: Config = toml::from_str(&fs::read_to_string(&p)?).with_context(|| format!("bad TOML in {}", p.display()))?;
        if cfg.warn_days >= cfg.archive_days {
            anyhow::bail!("{}: warn_days must be smaller than archive days", p.display());
        }
        Ok(cfg)
    }

    // all registered project folders, sorted
    pub fn projects(&self) -> Result<Vec<PathBuf>> {
        let p = self.root.join("projects.toml");
        if !p.exists() {
            return Ok(Vec::new());
        }
        let reg: Registry = toml::from_str(&fs::read_to_string(&p)?)?;
        Ok(reg.projects)
    }

    // add (or with `keep = false`, remove) a project folder in projects.toml
    pub fn register(&self, project: &Path, keep: bool) -> Result<()> {
        let mut projects = self.projects()?;
        projects.retain(|p| p != project);
        if keep {
            projects.push(project.to_path_buf());
        }
        projects.sort();
        write_atomic(&self.root.join("projects.toml"), &toml::to_string(&Registry { projects })?)
    }
}


/// write a file so that a crash can never leave it half-written: write a temporary file next to it, then rename it into place (a rename on the same disk is all-or-nothing)
pub fn write_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.tmp-univenv-{}", std::process::id()));
    // create_new never follows a link someone else left at that name
    let _ = fs::remove_file(&tmp);
    fs::File::options().write(true).create_new(true).open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
        .with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", tmp.display()))?;
    Ok(())
}

// the current time in unix seconds
pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    #[test]
    fn init_and_registry() {
        let home = Home { root: temp_dir("home") };
        assert!(!home.is_initialized());
        home.init().unwrap();
        home.init().unwrap(); // twice is fine
        assert!(home.is_initialized());
        home.register(Path::new("/p/b"), true).unwrap();
        home.register(Path::new("/p/a"), true).unwrap();
        home.register(Path::new("/p/a"), true).unwrap(); // no duplicates
        assert_eq!(home.projects().unwrap(), vec![PathBuf::from("/p/a"), PathBuf::from("/p/b")]);
        home.register(Path::new("/p/a"), false).unwrap();
        assert_eq!(home.projects().unwrap(), vec![PathBuf::from("/p/b")]);
    }

    #[test]
    fn config_defaults_and_check() {
        let home = Home { root: temp_dir("cfg") };
        assert_eq!(home.config().unwrap(), Config::default());
        fs::write(home.root.join("config.toml"), "warn_days = 40\n").unwrap();
        assert!(home.config().is_err());
    }
}