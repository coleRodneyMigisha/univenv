//! `univenv adopt <venv>`: turn an existing, normal virtual environment into a thin univenv one in place, without breaking it
//!     
//! 1. scan its site-packages; skip editable installs (they point at your source code)
//! 2. test which modules import BEFORE
//! 3. copy each package into the store (or find its pod already there)
//! 4. MOVE the packages's own files into venv/.univenv-backup (a rename: instant, no extra space)
//! 5. link the pods
//! 6. test which modules import AFTER
//! 7. anything that imported before but not after -> put every file back exactly (rollback) otherwise delete the backup: the space is now free


use crate::distinfo::{Dist, scan_site, script_name};
use crate::home::Home;
use crate::pod::{self, PodKey};
use crate::project::{self, Lock, Project, ProjectFile};
use crate::venv::{venv_python_version, venv_site};
use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;


#[derive(Debug, Default)]
pub struct AdoptReport {
    /// (pod, size  in bytes, true if the pod already existed = pure saving)
    pub pods: Vec<(PodKey, u64, bool)>,
    /// packages left alone, with the reson
    pub skipped: Vec<String>,
    /// bytes removed from the venv
    pub freed: u64,
    /// bytes added to the store (packages no other project had yet)
    pub stored: u64
}

const IMPORT_CHECK: &str = r#"
import importlib, sys
ok = []
for name in sys.argv[1:]:
    try:
        importlib.import_module(name)
        ok.append(name)
    except BaseException:
        pass
print("\n".join(ok))
"#;

/// which of `modules` can this venv's Python import? 
/// runs in a temporary folder so that files in the current folder cannot shadow real packages
pub fn importable(venv: &Path, modules: &[String]) -> Result<BTreeSet<String>> {
    let out = Command::new(venv.join("bin").join("python")).arg("-c").arg(IMPORT_CHECK).args(modules).current_dir(std::env::temp_dir()).output().with_context(|| format!("cannot run {}/bin/python", venv.display()))?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
}


/// the files of `dist` that live inside site-packages (these move to the backup and back)
fn own_files(dist: &Dist) -> Vec<String> {
    dist.record.iter().filter(|e| script_name(&e.path).is_none() && !e.path.starts_with("..") && !e.path.starts_with('/')).map(|e| e.path.clone()).collect()
}

/// the console scripts of `dist` (their names in venv/bin)
fn own_scripts(dist: &Dist) -> Vec<String> {
    dist.record.iter().filter_map(|e| script_name(&e.path)).map(String::from).collect()
}

/// move `rel` from `from` to `to`, creating folders
/// missing files are skipped
fn move_file(from: &Path, to: &Path, rel: &str) -> Result<bool> {
    let src = from.join(rel);
    if !src.exists() || src.is_dir() {
        return Ok(false);
    }
    let dst = to.join(rel);
    fs::create_dir_all(dst.parent().unwrap())?;
    fs::rename(&src, &dst).with_context(|| format!("cannot move {}", src.display()))?;
    Ok(true)
}

/// delete `__pycache__` folders (below the top level) whose parent no longer holds any .py file:
///     - compiled caches of code that has moved to the store
/// they are not listed in RECORD
fn remove_orphan_caches(root: &Path) {
    let caches: Vec<PathBuf> = walkdir::WalkDir::new(root).min_depth(2).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_dir() && e.file_name() == "__pycache__").map(|e| e.into_path()).collect();
    for cache in caches {
        let parent = cache.parent().unwrap();
        let has_py = fs::read_dir(parent).map(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "py"))).unwrap_or(true);
        if !has_py {
            let _ = fs::remove_dir_all(&cache);
        }
    }
}

/// delete folders left empty after moving files out (deepest first)
fn prune_empty_dirs(root: &Path) {
    let mut dirs: Vec<PathBuf> = walkdir::WalkDir::new(root).min_depth(1).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_dir()).map(|e| e.into_path()).collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(&d); // only succeeds when empty
    }
}


pub fn adopt(home: &Home, venv: &Path, dry_run: bool) -> Result<AdoptReport> {
    let venv = venv.canonicalize().with_context(|| format!("{} does not exist", venv.display()))?;
    if venv.join(project::PROJECT_FILE).exists() {
        bail!("{} is already managed by univenv", venv.display());
    }
    let site = venv_site(&venv)?;
    let python = venv_python_version(&venv)?;
    let (dists, problems) = scan_site(&site)?;
    let mut report = AdoptReport { skipped: problems, ..Default::default() };
    let mut chosen = Vec::new();

    for d in dists {
        if d.editable {
            report.skipped.push(format!("{} {} (editable install of your own code)", d.name, d.version));
        } else {
            chosen.push(d);
        }
    }
    for d in &chosen {
        let key = PodKey { name: d.name.clone(), version: d.version.clone(), tag: crate::names::pod_tag(&d.tags, &python) };
        let exists = key.dir(home).join(pod::MANIFEST).exists();
        report.freed += d.size();
        if !exists {
            report.stored += d.size();
        }
        report.pods.push((key, d.size(), exists));
    }
    if dry_run || chosen.is_empty() {
        return Ok(report);
    }
    home.init()?;

    let modules: Vec<String> = chosen.iter().flat_map(|d| d.top_level_modules()).collect::<BTreeSet<_>>().into_iter().collect();
    let before = importable(&venv, &modules)?;

    // copy into the store first: if this fails, the venv has not been touched at all
    let mut keys = Vec::new();
    for d in &chosen {
        keys.push(pod::import_dist(home, &site, d, &python)?.0);
    }

    // move the venv's own copies aside, link, and test
    let backup = venv.join(".univenv-backup");
    let _ = fs::remove_dir_all(&backup);
    let mut moved = Vec::new();
    let mut moved_scripts = Vec::new();
    let (bin, bin_backup) = (venv.join("bin"), backup.join("_venv_bin"));
    for d in &chosen {
        for rel in own_files(d) {
            if move_file(&site, &backup, &rel)? {
                moved.push(rel);
            }
        }
        // link() rewrites these scripts; keep the originals so a rollback can put them back
        for name in own_scripts(d) {
            if move_file(&bin, &bin_backup, &name)? {
                moved_scripts.push(name);
            }
        }
    }
    // an emptied x.dist-info folder left in site-packages would hide the pod's own metadata
    // (the package then reads its version as None), so remove those before testing
    for rel in &moved {
        let top = rel.split('/').next().unwrap_or_default();
        if top.ends_with(".dist-info") && site.join(top).is_dir() {
            prune_empty_dirs(&site.join(top));
            let _ = fs::remove_dir(site.join(top));
        }
    }
    keys.sort();
    let linked = project::link(home, &venv, &keys);
    // if linking failed, or Python cannot even run, nothing counts as importable: roll back
    // (A `?` here would return early and leave the venv half-adopted)
    let after = match &linked {
        Ok(()) => importable(&venv, &modules).unwrap_or_default(),
        Err(_) => BTreeSet::new()
    };

    let lost: Vec<&String> = before.difference(&after).collect();
    if linked.is_err() || !lost.is_empty() {
        // ROLLBACK: put every file back where it was, and remove our files
        for rel in &moved {
            move_file(&backup, &site, rel)?;
        }
        project::link(home, &venv, &[])?; // removes the scripts link() wrote..
        for name in &moved_scripts {
            move_file(&bin_backup, &bin, name)?; // ...and the originals come back
        }
        let _ = fs::remove_file(venv.join(".univenv-scripts"));
        let _ = fs::remove_dir(site.join("__pycache__")); // only if our hook's cache was all it held
        for f in ["_univenv.pth", "_univenv.txt", "_univenv_hook.py"] {
            let _ = fs::remove_file(site.join(f));
        }
        let _ = fs::remove_dir_all(&backup);
        linked?;
        bail!("adoption undone: these modules imported before but not after: {lost:?}");
    }
    fs::remove_dir_all(&backup)?;
    remove_orphan_caches(&site);
    prune_empty_dirs(&site);

    // the ven folder itself becomes the project (so shared venvs like ~/Code/.venv311 work too)
    let requirements = chosen.iter().map(|d| format!("{}=={}", d.name, d.version)).collect();
    let proj = Project { 
        dir: venv.clone(),
        file: ProjectFile {
            python: python.clone(),
            venv: ".".into(),
            requirements
        }
    };
    proj.save()?;
    proj.save_lock(&Lock { python, pod: keys.clone() })?;
    for k in &keys {
        pod::touch(home, k)?;
    }
    home.register(&venv, true)?;
    Ok(report)
}