//! projects: a folder with `univenv.toml` (what you asked for), a `univenv.lock` (exactly which pods that resolved to) and a thin virtual environment whose site-packages holds no packages, only a `_univenv.pth` file pointing at the pods in the store


use crate::distinfo::{is_venv_own, scan_site};
use crate::home::{Home, write_atomic};
use crate::names::{normalize, plain_name, requirement_name};
use crate::pod::{self, PodKey};
use crate::uvcli;
use crate::venv::{venv_python_version, venv_site};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};


pub const PROJECT_FILE: &str = "univenv.toml";
pub const LOCK_FILE: &str = "univenv.lock";
// copies of pods' own .pth files get this prefix in site-packages, so we can find them again
const PTH_PREFIX: &str = "_univenv_pth_";
// the package folders univenv built in site-packages by merging several pods (one per line)
const MERGED_LIST: &str = "_univenv_merged.txt";
const HOOK: &str = include_str!("hook.py");

fn default_venv() -> String {
    ".venv".to_string()
}

// univenv.toml: what you asked for
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    // e.g. "3.14"
    pub python: String,
    #[serde(default = "default_venv")]
    pub venv: String,
    #[serde(default)]
    pub requirements: Vec<String>
}

// univenv.lock: exactly what it resolved to
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub python: String,
    #[serde(default)]
    pub pod: Vec<PodKey>
}

#[derive(Debug, Clone)]
pub struct Project {
    pub dir: PathBuf,
    pub file: ProjectFile
}


impl Project {
    pub fn load(dir: &Path) -> Result<Project> {
        let p = dir.join(PROJECT_FILE);
        let text = fs::read_to_string(&p).with_context(|| format!("no {PROJECT_FILE} in {}", dir.display()))?;
        let file: ProjectFile = toml::from_str(&text).with_context(|| format!("bad TOML in {}", p.display()))?;
        // univenv writes into the venv, and this file can come with a cloned folder
        if Path::new(&file.venv).components().any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            bail!("{}: venv = {:?} must be a folder inside the project", p.display(), file.venv);
        }
        // ...nor may a link stand in for it: check the nearest part of the path that exists
        let mut there = dir.join(&file.venv);
        while there.symlink_metadata().is_err() && there.pop() {}
        if !matches!((there.canonicalize(), dir.canonicalize()), (Ok(a), Ok(b)) if a.starts_with(&b)) {
            bail!("{}: venv = {:?} is a link that leaves the project", p.display(), file.venv);
        }
        Ok(Project { dir: dir.to_path_buf(), file })
    }

    // the project containing `start`: the nearest folder upwards with a univenv.toml
    pub fn find(start: &Path) -> Result<Project> {
        let mut dir = Some(start);
        while let Some(d) = dir {
            if d.join(PROJECT_FILE).exists() {
                return Project::load(d);
            }
            dir = d.parent();
        }
        bail!("no {PROJECT_FILE} here or in any parent folder (run `univenv new .` first)")
    }

    pub fn save(&self) -> Result<()> {
        write_atomic(&self.dir.join(PROJECT_FILE), &toml::to_string(&self.file)?)
    }

    pub fn venv(&self) -> PathBuf {
        self.dir.join(&self.file.venv)
    }

    pub fn lock(&self) -> Result<Option<Lock>> {
        let p = self.dir.join(LOCK_FILE);
        if !p.exists() {
            return Ok(None);
        }
        let lock: Lock = toml::from_str(&fs::read_to_string(&p)?).with_context(|| format!("bad {}", p.display()))?;
        if let Some(k) = lock.pod.iter().find(|k| PodKey::parse(&k.to_string()).as_ref() != Some(*k)) {
            bail!("{}: {:?} is not a pod", p.display(), k.to_string());
        }
        Ok(Some(lock))
    }

    pub fn save_lock(&self, lock: &Lock) -> Result<()> {
        let header = "# Written by univenv: the exact pods this project uses. Do not edit by hand.\n";
        write_atomic(&self.dir.join(LOCK_FILE), &format!("{header}{}", toml::to_string(lock)?))
    }

    // add requirements (replacing any older requirement for the same package)
    pub fn add_requirements(&mut self, specs: &[String]) {
        for spec in specs {
            let name = requirement_name(spec);
            self.file.requirements.retain(|r| requirement_name(r) != name);
            self.file.requirements.push(spec.trim().to_string());
        }
    }

    // remove every requirement for `name`
    // returns false if there was none
    pub fn remove_requirement(&mut self, name: &str) -> bool {
        let before = self.file.requirements.len();
        let name = normalize(name);
        self.file.requirements.retain(|r| requirement_name(r) != name);
        self.file.requirements.len() != before
    }
}


/// point a venv at exactly `pods`: rewrite _univenv.pth, _univenv.txt, the hook, copies of the pods' own .pth files, and the console scripts in venv/bin
/// everything univenv wrote before is removed first, so running it twice gives the same result
pub fn link(home: &Home, venv: &Path, pods: &[PodKey]) -> Result<()> {
    let site = venv_site(venv)?;
    // 1. remove what we wrote last time
    for entry in fs::read_dir(&site)? {
        let p = entry?.path();
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        if name.starts_with(PTH_PREFIX) || matches!(name.as_str(), "_univenv.pth" | "_univenv.txt" | "_univenv_hook.py") {
            fs::remove_file(&p)?;
        }
    }
    // packages merged from several pods last time (see `merge_split_packages`)
    if let Ok(old) = fs::read_to_string(site.join(MERGED_LIST)) {
        for name in old.lines().filter(|l| plain_name(l)) {
            let _ = fs::remove_dir_all(site.join(name));
        }
    }
    let _ = fs::remove_file(site.join(MERGED_LIST));
    // python's compiled cache of our hook (written the first time the hook ran)
    if let Ok(entries) = fs::read_dir(site.join("__pycache__")) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("_univenv_hook.") {
                fs::remove_file(e.path())?;
            }
        }
    }
    let scripts_list = venv.join(".univenv-scripts");
    if let Ok(old) = fs::read_to_string(&scripts_list) {
        for name in old.lines().filter(|l| plain_name(l) && !is_venv_own(l)) {
            let _ = fs::remove_file(venv.join("bin").join(name));
        }
    }

    // 2. the list of pods, for the hook
    let mut txt = format!("store={}\nusage={}\n", home.store().display(), home.usage().display());
    let mut pth = String::from("# Written by univenv: each line puts one shared pod on sys.path.\n");
    let mut scripts = Vec::new();
    for key in pods {
        let dir = key.dir(home);
        txt.push_str(&format!("pod={key}\n"));
        pth.push_str(&format!("{}\n", dir.display()));

        // 3. a pod's own .pth files only run if they sit in site-packages itself
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries {
                let p = e?.path();
                if p.extension().is_some_and(|x| x == "pth") {
                    let fname = p.file_name().unwrap().to_string_lossy().to_string();
                    fs::copy(&p, site.join(format!("{PTH_PREFIX}{}_{fname}", key.name)))?;
                }
            }
        }

        // 4. console scripts, with the first line pointing at THIS venv's python
        if let Ok(entries) = fs::read_dir(dir.join("_bin")) {
            for e in entries {
                let p = e?.path();
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                if is_venv_own(&name) {
                    continue;
                }
                let script = repoint(fs::read(&p)?, &venv.join("bin").join("python"));
                let dst = venv.join("bin").join(&name);
                let _ = fs::remove_file(&dst); // never write through a link
                fs::write(&dst, script)?;
                fs::set_permissions(&dst, fs::Permissions::from_mode(0o755))?;
                scripts.push(name);
            }
        }
    }
    pth.push_str("import _univenv_hook\n");
    let merged = merge_split_packages(home, &site, pods)?;
    for (dir, keys) in &merged {
        let names: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        txt.push_str(&format!("merged={dir}|{}\n", names.join("|")));
    }
    if !merged.is_empty() {
        let list: Vec<&str> = merged.iter().map(|(d, _)| d.as_str()).collect();
        write_atomic(&site.join(MERGED_LIST), &list.join("\n"))?;
    }
    write_atomic(&site.join("_univenv.txt"), &txt)?;
    write_atomic(&site.join("_univenv_hook.py"), HOOK)?;
    write_atomic(&site.join("_univenv.pth"), &pth)?;
    scripts.sort();
    write_atomic(&scripts_list, &scripts.join("\n"))?;
    Ok(())
}


/// a pod's console script with its first line pointing at `python`. Scripts of other languages (sh, bash) stay as they are.
fn repoint(body: Vec<u8>, python: &Path) -> Vec<u8> {
    let rest = match body.strip_prefix(b"#!") {
        Some(after) => {
            let mut lines = after.splitn(2, |b| *b == b'\n');
            if !lines.next().unwrap_or_default().windows(6).any(|w| w == b"python") {
                return body;
            }
            lines.next().unwrap_or_default()
        }
        None => &body[..],
    };
    let python = python.display().to_string();
    // the kernel cuts a #! line at the first space (and at 127 bytes): then go through sh, as pip and uv do
    let head = if python.len() > 125 || python.contains(char::is_whitespace) {
        let quoted = python.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`");
        format!("#!/bin/sh\n'''exec' \"{quoted}\" \"$0\" \"$@\"\n' '''\n")
    } else {
        format!("#!{python}\n")
    };
    [head.as_bytes(), rest].concat()
}

/// Some distributions share one package folder: PySide6 puts `PySide6/` in three wheels, and only one has the
/// `__init__.py`. On `sys.path` Python takes that one folder and never looks at the others, so `PySide6.QtCore`
/// vanishes. For every top-level folder that is in two or more pods and has an `__init__.py` in at least one,
/// build the merged folder in site-packages out of HARD links (no extra space; hard, not soft, because Qt finds
/// its libraries relative to the path a library was opened by). Returns (folder, pods that contributed).
fn merge_split_packages(home: &Home, site: &Path, pods: &[PodKey]) -> Result<Vec<(String, Vec<PodKey>)>> {
    let mut seen: std::collections::BTreeMap<String, Vec<PodKey>> = Default::default();
    for key in pods {
        let Ok(entries) = fs::read_dir(key.dir(home)) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && !name.ends_with(".dist-info") && !name.ends_with(".egg-info") && name != "_bin" && name != "__pycache__" {
                seen.entry(name).or_default().push(key.clone());
            }
        }
    }
    let mut merged: Vec<(String, Vec<PodKey>)> = Vec::new();
    for (name, keys) in seen {
        if keys.len() < 2 || !keys.iter().any(|k| k.dir(home).join(&name).join("__init__.py").exists()) {
            continue;
        }
        // last time's merged folders are already gone, so anything here is somebody's real files: leave it alone
        let target = site.join(&name);
        if target.symlink_metadata().is_ok() {
            continue;
        }
        // on record before it is built: after a kill, the next link still knows it is ours to remove
        let list: Vec<&str> = merged.iter().map(|(d, _)| d.as_str()).chain([name.as_str()]).collect();
        write_atomic(&site.join(MERGED_LIST), &list.join("\n"))?;
        for key in &keys {
            hard_link_tree(&key.dir(home).join(&name), &target)?;
        }
        merged.push((name, keys));
    }
    Ok(merged)
}

/// link every file of `src` into `dst` (folders are created, existing files are kept: the first pod wins)
fn hard_link_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let (from, to) = (e.path(), dst.join(e.file_name()));
        if e.file_name() == "__pycache__" {
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_dir() {
            hard_link_tree(&from, &to)?;
        } else if !to.exists() {
            if kind.is_symlink() {
                std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
            } else if fs::hard_link(&from, &to).is_err() {
                fs::copy(&from, &to)?;
            }
        }
    }
    Ok(())
}

/// what `sync` did
#[derive(Debug, Default)]
pub struct SyncReport {
    pub pods: Vec<PodKey>,
    pub created: Vec<PodKey>
}

// make the project's environment match univenv.toml: create the venv if needed, let uv resolve and install the requirements into a scratch folder, turn each installed package into a pod (or reuse the existing pod), link the pods, and write the lock file.
pub fn sync(home: &Home, project: &Project, online: bool) -> Result<SyncReport> {
    home.init()?;
    let venv = project.venv();
    if !venv.join("pyvenv.cfg").exists() {
        uvcli::create_venv(&project.dir, &venv, &project.file.python)?;
    }
    let python = venv_python_version(&venv)?;
    let mut report = SyncReport::default();
    if !project.file.requirements.is_empty() {
        let scratch = home.incoming().join(format!("resolve-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let result = (|| -> Result<()> {
            uvcli::install_into(
                &scratch, 
                &venv.join("bin").join("python"),
                &project.file.requirements,
                &home.config()?.uv_args, 
                online
            )?;
            let (dists, problems) = scan_site(&scratch)?;
            if let Some(p) = problems.first() {
                bail!("could not read an installed package: {p}");
            }
            for d in &dists {
                let (key, created) = pod::import_dist(home, &scratch, d, &python)?;
                if created {
                    report.created.push(key.clone());
                }
                report.pods.push(key);
            }
            Ok(())
        })();
        let _ = fs::remove_dir_all(&scratch); //always clean up, success or not
        result?;
    }
    report.pods.sort();
    link(home, &venv, &report.pods)?;
    for key in &report.pods {
        pod::touch(home, key)?; // a pod a project just asked for counts as used
    }
    project.save_lock(&Lock { python, pod: report.pods.clone() })?;
    home.register(&project.dir, true)?;
    Ok(report)
}
#[cfg(test)]
mod split_package_tests {
    use super::*;
    use crate::testutil::temp_dir;

    fn pod(home: &Home, name: &str, files: &[(&str, &str)]) -> PodKey {
        let key = PodKey { name: name.into(), version: "1.0".into(), tag: "any".into() };
        for (path, body) in files {
            let f = key.dir(home).join(path);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, body).unwrap();
        }
        key
    }

    #[test]
    fn a_package_folder_shared_by_two_pods_is_merged_with_hard_links() {
        let home = Home { root: temp_dir("split") };
        let a = pod(&home, "shell", &[("Shell/__init__.py", "x = 1\n"), ("Shell/core.py", "")]);
        let b = pod(&home, "shell-extra", &[("Shell/extra.py", "y = 2\n")]);
        let c = pod(&home, "plain", &[("plain/__init__.py", "")]);
        let site = temp_dir("split_site");
        let merged = merge_split_packages(&home, &site, &[a.clone(), b.clone(), c]).unwrap();
        assert_eq!(merged.len(), 1, "only Shell is split: {merged:?}");
        assert_eq!(merged[0].0, "Shell");
        for f in ["__init__.py", "core.py", "extra.py"] {
            assert!(site.join("Shell").join(f).exists(), "{f} is missing from the merged folder");
        }
        assert!(!site.join("plain").exists(), "a package in one pod stays in its pod");
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(site.join("Shell/extra.py")).unwrap().ino(), fs::metadata(b.dir(&home).join("Shell/extra.py")).unwrap().ino());
    }

    #[test]
    fn a_namespace_package_split_over_pods_is_left_to_the_pth_file() {
        let home = Home { root: temp_dir("ns") };
        let a = pod(&home, "ns-a", &[("ns/a.py", "")]);
        let b = pod(&home, "ns-b", &[("ns/b.py", "")]);
        let site = temp_dir("ns_site");
        assert!(merge_split_packages(&home, &site, &[a, b]).unwrap().is_empty());
    }
}
