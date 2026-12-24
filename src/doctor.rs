//! Health checks (`univenv doctor`) and the space report (`univenv stats`).

use crate::distinfo::{read_dist, script_name};
use crate::gc::list_archives;
use crate::home::Home;
use crate::pod::{self, Manifest};
use crate::project::Project;
use crate::venv::venv_site;
use anyhow::Result;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;

/// RECORD's hash format: "sha256=" + URL-safe base64 of the digest, without "=" padding.
pub fn record_hash(bytes: &[u8]) -> String {
    format!("sha256={}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(bytes)))
}

/// Check one pod's files against the hashes in its own RECORD. Returns the files that differ.
pub fn verify_pod(home: &Home, m: &Manifest) -> Result<Vec<String>> {
    let dir = m.key().dir(home);
    let mut bad = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let p = entry?.path();
        if !p.extension().is_some_and(|e| e == "dist-info") {
            continue;
        }
        for rec in read_dist(&p)?.record {
            let Some(want) = rec.hash.as_deref() else { continue };
            if !want.starts_with("sha256=") {
                continue;
            }
            let file = match script_name(&rec.path) {
                Some(s) => dir.join("_bin").join(s),
                None if rec.path.starts_with("..") => continue,
                None => dir.join(&rec.path),
            };
            match fs::read(&file) {
                Ok(bytes) if record_hash(&bytes) == want => {}
                Ok(_) => bad.push(format!("{}: changed", rec.path)),
                Err(_) => bad.push(format!("{}: missing", rec.path)),
            }
        }
    }
    Ok(bad)
}

/// Everything that looks wrong, as human-readable lines (empty = healthy).
pub fn doctor(home: &Home, verify: bool) -> Result<Vec<String>> {
    let mut out = Vec::new();
    if !home.is_initialized() {
        out.push(format!("{} is not set up: run `univenv init`", home.root.display()));
        return Ok(out);
    }
    if let Ok(entries) = fs::read_dir(home.incoming()) {
        for e in entries.flatten() {
            out.push(format!("leftover from an interrupted run (safe to delete): {}", e.path().display()));
        }
    }
    for dir in home.projects()? {
        let project = match Project::load(&dir) {
            Ok(project) => project,
            Err(_) if !dir.join(crate::project::PROJECT_FILE).exists() => {
                out.push(format!("{}: project folder or univenv.toml is gone (`univenv forget` it)", dir.display()));
                continue;
            }
            Err(e) => {
                out.push(format!("{}: {e:#}", dir.display())); // still there, but refused: say why
                continue;
            }
        };
        let venv = project.venv();
        match venv_site(&venv) {
            Ok(site) => {
                for f in ["_univenv.pth", "_univenv_hook.py", "_univenv.txt"] {
                    if !site.join(f).exists() {
                        out.push(format!("{}: {f} missing from the venv (run `univenv sync`)", dir.display()));
                    }
                }
            }
            Err(e) => out.push(format!("{}: {e:#} (run `univenv sync`)", dir.display())),
        }
        let lock = match project.lock() {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                out.push(format!("{}: no univenv.lock (run `univenv sync`)", dir.display()));
                continue;
            }
            Err(e) => {
                out.push(format!("{}: {e:#}", dir.display()));
                continue;
            }
        };
        for key in &lock.pod {
            if key.dir(home).join(pod::MANIFEST).exists() {
                continue;
            }
            if key.archive_file(home).exists() {
                out.push(format!("{}: {key} is archived (run `univenv restore`)", dir.display()));
            } else {
                out.push(format!("{}: {key} is missing (run `univenv sync`)", dir.display()));
            }
        }
    }
    if verify {
        for m in pod::list(home)? {
            match verify_pod(home, &m) {
                Ok(problems) => out.extend(problems.into_iter().map(|p| format!("{}: {p}", m.key()))),
                Err(e) => out.push(format!("{}: cannot check: {e:#}", m.key())),
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct Stats {
    pub pods: usize,
    pub store_bytes: u64,
    pub archives: usize,
    pub archive_bytes: u64,
    pub projects: usize,
    /// What the projects' packages would take if every project had its own copies.
    pub without_univenv: u64,
}

pub fn stats(home: &Home) -> Result<Stats> {
    let pods = pod::list(home)?;
    let sizes: BTreeMap<String, u64> = pods.iter().map(|m| (m.key().to_string(), m.size)).collect();
    let archives = list_archives(home)?;
    let mut s = Stats {
        pods: pods.len(),
        store_bytes: pods.iter().map(|m| m.size).sum(),
        archives: archives.len(),
        archive_bytes: archives.iter().map(|a| a.1).sum(),
        ..Default::default()
    };
    for dir in home.projects()? {
        if let Ok(Some(lock)) = Project::load(&dir).and_then(|p| p.lock()) {
            s.projects += 1;
            s.without_univenv += lock.pod.iter().filter_map(|k| sizes.get(&k.to_string())).sum::<u64>();
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_hash_matches_python() {
        // python3 -c "import hashlib,base64;print(base64.urlsafe_b64encode(hashlib.sha256(b'hello\n').digest()).rstrip(b'='))"
        assert_eq!(record_hash(b"hello\n"), "sha256=WJG1tSLV3whtD_CxEPvZ0hu0_HFjrzTQgoai6Eb2vgM");
    }
}
