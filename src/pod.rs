//! pods: one folder in the store per (package, version, tag), shared by every project that needs it
//! 
//! store/reusets/2.34.2/any/
//!     requests/...            the package's files, laid out exactly as in site-packages
//!     requests-2.34.2.dist-info/...   its metadata (so, importlib.metadata still finds it)
//!     _bin/                   its console scripts, if any
//!     univenv-pod.toml        our manifest: name, version, tag, size, created


use crate::distinfo::{self, Dist};
use crate::home::{Home, unix_now, write_atomic};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "univenv-pod.toml";

/// Identifies a pod. Written "name==version==tag", e.g. "requests==2.34.2==any".
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PodKey {
    pub name: String,
    pub version: String,
    pub tag: String,
}

impl fmt::Display for PodKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}=={}=={}", self.name, self.version, self.tag)
    }
}

impl PodKey {
    /// Parse "name==version==tag".
    pub fn parse(text: &str) -> Option<PodKey> {
        let mut parts = text.split("==");
        let (name, version, tag) = (parts.next()?, parts.next()?, parts.next()?);
        // each part names a folder in the store
        if parts.next().is_some() || ![name, version, tag].iter().all(|p| crate::names::plain_name(p)) {
            return None;
        }
        Some(PodKey { 
            name: name.into(), 
            version: version.into(), 
            tag: tag.into() 
        })
    }
    pub fn dir(&self, home: &Home) -> PathBuf {
        home.store().join(&self.name).join(&self.version).join(&self.tag)
    }

    pub fn marker(&self, home: &Home) -> PathBuf {
        home.usage().join(self.to_string())
    }

    pub fn archive_file(&self, home: &Home) -> PathBuf {
        home.archive().join(format!("{self}.tar.gz"))
    }
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub tag: String,
    /// bytes, from RECORD
    pub size: u64,
    pub files: u64,
    /// unix seconds when the pod was created
    pub created: i64
}

impl Manifest {
    pub fn key(&self) -> PodKey {
        PodKey { name: self.name.clone(), version: self.version.clone(), tag: self.tag.clone() }
    }

    pub fn load(pod_dir: &Path) -> Result<Manifest> {
        let p = pod_dir.join(MANIFEST);
        Ok(toml::from_str(&fs::read_to_string(&p).with_context(|| format!("no manifest {}", p.display()))?)?)
    }
}


/// Copy one installed package (`dist`, found in `site`) into the store. If the pod already exists, nothing is copied: that is the deduplication. Returns (key, true if the pod was created now).
pub fn import_dist(home: &Home, site: &Path, dist: &Dist, python: &str) -> Result<(PodKey, bool)> {
    let key = PodKey {
        name: dist.name.clone(),
        version: dist.version.clone(),
        tag: crate::names::pod_tag(&dist.tags, python),
    };
    let final_dir = key.dir(home);
    if final_dir.join(MANIFEST).exists() {
        return Ok((key, false));
    }
    // Build the pod in .incoming first, then move it into place in one rename. If anything fails half-way, the store never contains a half-copied pod.
    if PodKey::parse(&key.to_string()).as_ref() != Some(&key) {
        bail!("{key}: not a usable package name and version");
    }
    let tmp = home.incoming().join(format!("{key}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    let mut files = 0u64;
    for entry in &dist.record {
        let src = site.join(&entry.path);
        let dst = if let Some(script) = distinfo::script_name(&entry.path) {
            tmp.join("_bin").join(script)
        } else if entry.path.starts_with("..") || entry.path.starts_with('/') {
            continue; // data files installed outside site-packages (man pages ...): not shared
        } else {
            tmp.join(&entry.path)
        };
        if src.is_dir() {
            continue; // pip lists some __pycache__ folders in RECORD; their files are not ours to copy
        }
        if !src.exists() {
            if entry.hash.is_some() {
                bail!("{key}: {} is listed in RECORD but missing on disk", src.display());
            }
            continue; // e.g. a .pyc that was never generated
        }
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::copy(&src, &dst).with_context(|| format!("cannot copy {}", src.display()))?;
        files += 1;
    }
    let manifest = Manifest {
        name: key.name.clone(),
        version: key.version.clone(),
        tag: key.tag.clone(),
        size: dist.size(),
        files,
        created: unix_now(),
    };
    write_atomic(&tmp.join(MANIFEST), &toml::to_string(&manifest)?)?;
    fs::create_dir_all(final_dir.parent().unwrap())?;
    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)?; // no manifest: what is left of an interrupted delete
    }
    fs::rename(&tmp, &final_dir).with_context(|| format!("cannot move pod into {}", final_dir.display()))?;
    Ok((key, true))
}


/// every pod in the store (those with a manifest), sorted by the key
pub fn list(home: &Home) -> Result<Vec<Manifest>> {
    let mut out = Vec::new();
    let store = home.store();
    if !store.exists() {
        return Ok(out);
    }
    for name in fs::read_dir(&store)? {
        let name = name?.path();
        // a stray file (a .DS_Store, an editor's backup) is not a pod and must not stop gc
        if !name.is_dir() || name.file_name().is_some_and(|n| n == ".incoming") {
            continue;
        }
        for version in fs::read_dir(&name)? {
            let version = version?.path();
            if !version.is_dir() {
                continue;
            }
            for tag in fs::read_dir(version)? {
                let dir = tag?.path();
                if let Ok(m) = Manifest::load(&dir) {
                    out.push(m);
                }
            }
        }
    }
    out.sort_by_key(|m| m.key());
    Ok(out)
}

/// When was this pod last imported? The usage marker's modification time if it exists, otherwise the time the pod was created (a new pod counts as just used).
pub fn last_used(home: &Home, m: &Manifest) -> i64 {
    fs::metadata(m.key().marker(home))
        .and_then(|md| md.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(m.created)
        .max(m.created)
}

/// Mark a pod as used now (create the marker or update its time).
pub fn touch(home: &Home, key: &PodKey) -> Result<()> {
    let marker = key.marker(home);
    fs::create_dir_all(home.usage())?;
    let f = fs::OpenOptions::new().create(true).append(true).open(&marker)?;
    f.set_modified(std::time::SystemTime::now())?;
    Ok(())
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::distinfo::scan_site;
    use crate::testutil::{fake_dist, temp_dir};

    #[test]
    fn key_round_trip() {
        let k = PodKey::parse("requests==2.34.2==any").unwrap();
        assert_eq!(k.to_string(), "requests==2.34.2==any");
        assert!(PodKey::parse("requests==2").is_none());
        assert!(PodKey::parse("a==b==c==d").is_none());
    }

    #[test]
    fn import_copies_once_and_dedupes() {
        let home = Home { root: temp_dir("pod_home") };
        home.init().unwrap();
        let site = temp_dir("pod_site");
        fake_dist(&site, "demo", "1.0", "py3-none-any", &[("demo/__init__.py", "X = 1\n")], & [("demo-cli", "#!/usr/bin/python3\nprint(1)\n")]);
        let (dists, _) = scan_site(&site).unwrap();
        let (key, created) = import_dist(&home, &site, &dists[0], "3.14").unwrap();
        assert!(created);
        assert_eq!(key.to_string(), "demo==1.0==any");
        let dir = key.dir(&home);
        assert!(dir.join("demo/__init__.py").exists());
        assert!(dir.join("demo-1.0.dist-info/METADATA").exists());
        assert!(dir.join("_bin/demo-cli").exists());
        let (_, again) = import_dist(&home, &site, &dists[0], "3.11").unwrap();
        assert!(!again, "same version and tag must not be copied twice");
        let all = list(&home).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].files, 5); // __init__.py, script, METADATA, WHEEL, RECORD
        assert!(!home.incoming().join(format!("{key}-{}", std::process::id())).exists());
    }

    #[test]
    fn import_skips_folders_listed_in_record() {
        let home = Home { root: temp_dir("pod_dir_home") };
        home.init().unwrap();
        let site = temp_dir("pod_dir_site");
        fake_dist(&site, "demo", "1.0", "py3-none-any", &[("demo/__init__.py", "X = 1\n")], &[]);
        fs::create_dir_all(site.join("demo/__pycache__")).unwrap();
        let record = site.join("demo-1.0.dist-info/RECORD");
        let text = fs::read_to_string(&record).unwrap() + "demo/__pycache__,,\n";
        fs::write(&record, text).unwrap();
        let (dists, _) = scan_site(&site).unwrap();
        let (key, _) = import_dist(&home, &site, &dists[0], "3.14").unwrap();
        assert!(key.dir(&home).join("demo/__init__.py").exists());
    }

    #[test]
    fn last_used_follows_the_marker() {
        let home = Home { root: temp_dir("pod_used") };
        home.init().unwrap();
        let m = Manifest { name: "x".into(), version: "1".into(), tag:"any".into(), size: 0, files: 0, created: 1000};
        assert_eq!(last_used(&home, &m), 1000);
        touch(&home, &m.key()).unwrap();
        assert!(last_used(&home, &m) > 1_700_000_000);
    }
}