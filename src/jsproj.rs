//! JavaScript projects, through pnpm.
//!
//! pnpm keeps every package version once, in a content-addressed store, and fills each project's
//! node_modules with hard links into it: the same idea as univenv's pods, done by a tool built for
//! Node's module layout. univenv points pnpm at a store inside ~/univenv and adds what pnpm lacks:
//! dormancy, adoption of existing npm projects, and one `stats` for every language.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::home::Home;

/// Which pnpm to run: $UNIVENV_PNPM, else ~/univenv/pnpm/pnpm (installed on night 3), else `pnpm`.
pub fn pnpm_program(home: &Home) -> PathBuf {
    if let Some(p) = std::env::var_os("UNIVENV_PNPM").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let own = home.root.join("pnpm").join("pnpm");
    if own.is_file() { own } else { PathBuf::from("pnpm") }
}

pub fn store_dir(home: &Home) -> PathBuf {
    home.root.join("pnpm-store")
}

pub fn cache_dir(home: &Home) -> PathBuf {
    home.root.join("pnpm-cache")
}

/// The full argument list for one pnpm call: the command, univenv's store and cache, and
/// --offline unless the user said --online. (A pure function, so it is unit-tested.)
pub fn pnpm_args(home: &Home, args: &[&str], online: bool) -> Vec<String> {
    let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    v.push("--store-dir".into());
    v.push(store_dir(home).display().to_string());
    v.push("--cache-dir".into());
    v.push(cache_dir(home).display().to_string());
    // pnpm never runs packages' install scripts unless you approve them (`pnpm approve-builds`):
    // good, that is how many npm attacks work. But pnpm 12 also FAILS the install when it skipped
    // one; this makes it a warning instead, so the install completes and the scripts stay off.
    v.push("--config.strict-dep-builds=false".into());
    if !online {
        v.push("--offline".into());
    }
    v
}

/// Run pnpm in `dir`. Its own output goes straight to the terminal.
pub fn pnpm(home: &Home, dir: &Path, args: &[&str], online: bool) -> Result<()> {
    let program = pnpm_program(home);
    let status = Command::new(&program)
        .args(pnpm_args(home, args, online))
        .current_dir(dir)
        .status()
        .with_context(|| format!("cannot run {} (night 3 installs it into ~/univenv/pnpm)", program.display()))?;
    if !status.success() {
        let hint = if online { "" } else { " (offline: the package may not be in univenv's pnpm store yet; try again with --online)" };
        bail!("pnpm {} failed{hint}", args.join(" "));
    }
    Ok(())
}

/// A minimal package.json for a new project. Node's built-in test runner needs no packages.
pub fn package_json(package: &str) -> String {
    format!(r#"{{
  "name": "{package}",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {{
    "test": "node --test"
  }}
}}
"#)
}

/// What `adopt --convert` did.
#[derive(Debug, Default)]
pub struct Convert {
    pub old_node_modules: u64,
    pub imported_lockfile: bool,
}

/// Convert an npm project to pnpm with univenv's store, keeping the exact versions in
/// package-lock.json (`pnpm import`). The old node_modules is moved aside first and put back if
/// anything fails, so the project is never left half-converted.
pub fn convert(home: &Home, dir: &Path, online: bool) -> Result<Convert> {
    let nm = dir.join("node_modules");
    let backup = dir.join("node_modules.univenv-backup");
    if backup.exists() {
        bail!("{} exists: a previous conversion was interrupted; check it, then remove or rename it", backup.display());
    }
    let had_pnpm_lock = crate::dormant::is_pnpm_managed(dir);
    let mut report = Convert { old_node_modules: crate::tracked::dir_size(&nm), ..Default::default() };
    if nm.exists() {
        fs::rename(&nm, &backup).context("cannot move node_modules aside")?;
    }
    let result = (|| -> Result<()> {
        if !had_pnpm_lock && dir.join("package-lock.json").is_file() {
            pnpm(home, dir, &["import"], online)?;
            report.imported_lockfile = true;
        }
        pnpm(home, dir, &["install"], online)
    })();
    match result {
        Ok(()) => {
            if backup.exists() {
                fs::remove_dir_all(&backup).context("converted, but cannot remove the old node_modules")?;
            }
            keep_pnpm_lock_local(dir);
            Ok(report)
        }
        Err(e) => {
            // Roll back: remove what pnpm made, put the old folder and files back as they were.
            let _ = fs::remove_dir_all(&nm);
            if backup.exists() {
                fs::rename(&backup, &nm).context("ROLLBACK FAILED: node_modules.univenv-backup holds your old node_modules")?;
            }
            if !had_pnpm_lock {
                let _ = fs::remove_file(dir.join("pnpm-lock.yaml"));
            }
            Err(e.context("conversion failed; the project is back as it was"))
        }
    }
}

/// A project must still install with plain npm on any other machine, so univenv's pnpm lockfile
/// stays local: when the project keeps a package-lock.json, ignore pnpm-lock.yaml in git.
fn keep_pnpm_lock_local(dir: &Path) {
    if !dir.join("package-lock.json").is_file() {
        return;
    }
    let ignore = dir.join(".gitignore");
    if ignore.is_symlink() {
        return;
    }
    let old = fs::read_to_string(&ignore).unwrap_or_default();
    if old.lines().any(|l| l.trim() == "pnpm-lock.yaml") {
        return;
    }
    let sep = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
    let _ = fs::write(&ignore, format!("{old}{sep}# univenv keeps its own pnpm lockfile locally; the repo uses package-lock.json (npm)\npnpm-lock.yaml\n"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    #[test]
    fn arguments_point_pnpm_at_univenv() {
        let home = Home { root: PathBuf::from("/u") };
        assert_eq!(pnpm_args(&home, &["add", "react"], false),
                   ["add", "react", "--store-dir", "/u/pnpm-store", "--cache-dir", "/u/pnpm-cache",
                    "--config.strict-dep-builds=false", "--offline"]);
        assert!(!pnpm_args(&home, &["install"], true).contains(&"--offline".to_string()));
    }

    #[test]
    fn new_package_json_is_valid() {
        let text = package_json("my-app");
        assert!(text.contains("\"name\": \"my-app\"") && text.contains("node --test"));
    }

    #[test]
    fn failed_conversion_rolls_back() {
        let home = Home { root: temp_dir("convhome") };
        let d = temp_dir("conv");
        fs::write(d.join("package.json"), package_json("x")).unwrap();
        fs::write(d.join("package-lock.json"), "{}").unwrap();
        fs::create_dir_all(d.join("node_modules/left-pad")).unwrap();
        fs::write(d.join("node_modules/left-pad/index.js"), "module.exports = 1").unwrap();
        // SAFETY of the test: a pnpm that always fails.
        unsafe { std::env::set_var("UNIVENV_PNPM", "/bin/false") };
        assert!(convert(&home, &d, false).is_err());
        unsafe { std::env::remove_var("UNIVENV_PNPM") };
        assert_eq!(fs::read_to_string(d.join("node_modules/left-pad/index.js")).unwrap(), "module.exports = 1");
        assert!(!d.join("node_modules.univenv-backup").exists() && !d.join("pnpm-lock.yaml").exists());
    }

    #[test]
    fn pnpm_lock_is_ignored_once_when_package_lock_stays() {
        let d = temp_dir("keeplocal");
        keep_pnpm_lock_local(&d);
        assert!(!d.join(".gitignore").exists());
        fs::write(d.join("package-lock.json"), "{}").unwrap();
        fs::write(d.join(".gitignore"), "node_modules").unwrap();
        keep_pnpm_lock_local(&d);
        keep_pnpm_lock_local(&d);
        let g = fs::read_to_string(d.join(".gitignore")).unwrap();
        assert_eq!(g.matches("pnpm-lock.yaml").count(), 1);
        assert!(g.starts_with("node_modules\n"));
    }
}
