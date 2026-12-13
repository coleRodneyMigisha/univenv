//! projects: a folder with `univenv.toml` (what you asked for), a `univenv.lock` (exactly which pods that resolved to) and a thin virtual environment whose site-packages holds no packages, only a `_univenv.pth` file pointing at the pods in the store


use crate::distinfo::scan_site;
use crate::home::{Home, write_atomic};
use crate::names::{normalize, requirement_name};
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
        let file = toml::from_str(&text).with_context(|| format!("bad TOML in {}", p.display()))?;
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
        Ok(Some(toml::from_str(&fs::read_to_string(&p)?).with_context(|| format!("bad {}", p.display()))?))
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
        for name in old.lines().filter(|l| !l.is_empty()) {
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
                let body = fs::read(&p)?;
                let rest = match body.strip_prefix(b"#!") {
                    Some(after) => after.splitn(2, |b| *b == b'\n').nth(1).unwrap_or(&[]).to_vec(), 
                    None => body.clone()
                };
                let mut script = format!("#!{}\n", venv.join("bin").join("python").display()).into_bytes();
                script.extend_from_slice(&rest);
                let dst = venv.join("bin").join(&name);
                fs::write(&dst, script)?;
                fs::set_permissions(&dst, fs::Permissions::from_mode(0o755))?;
                scripts.push(name);
            }
        }
    }
    pth.push_str("import _univenv_hook\n");
    write_atomic(&site.join("_univenv.txt"), &txt)?;
    write_atomic(&site.join("_univenv_hook.py"), HOOK)?;
    write_atomic(&site.join("_univenv.pth"), &pth)?;
    scripts.sort();
    write_atomic(&scripts_list, &scripts.join("\n"))?;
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
        uvcli::create_venv(&venv, &project.file.python)?;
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