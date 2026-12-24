//! Dormant pods: warn at `warn_days` without an import, archive at `archive_days`
//! Archiving = pack the pod into archive/<key>.tar.gz, then delete the pod folder
//! Restoring = unpack it again
//! Purging = delete old archives for good


use crate::home::{Config, Home, unix_now};
use crate::pod::{self, Manifest, PodKey};
use anyhow::{Context, Result, bail};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::fs;


const DAY: i64 = 86_400;

#[derive(Debug, Clone)]
pub struct PodAge {
    pub manifest: Manifest,
    pub idle_days: i64
}

#[derive(Debug, Default)]
pub struct Plan {
    /// idle for warn_days or more (but less than archive_days): will be archived soon
    pub warn: Vec<PodAge>,
    /// idle for archive_days or more: archive now
    pub archive: Vec<PodAge>
}

/// sort every pod into "fine", "warn" or "archive" according to how long it has been idle
pub fn plan(home: &Home, cfg: &Config, now: i64) -> Result<Plan> {
    let mut p = Plan::default();
    for m in pod::list(home)? {
        let idle_days = (now - pod::last_used(home, &m)).max(0) / DAY;
        let age = PodAge {
            manifest: m,
            idle_days
        };
        if idle_days >= cfg.archive_days as i64 {
            p.archive.push(age);
        } else if idle_days >= cfg.warn_days as i64 {
            p.warn.push(age);
        }
    }
    Ok(p)
}


/// pack a pod into .tar.gz in the archive folder, then delete the pods
/// returns the archive's size
/// the archive is written under a temporary name and renamed when complete, and the pod is only deleted after that, so an interruption can never lose the pod
pub fn archive_pod(home: &Home, key: &PodKey) -> Result<u64> {
    let dir = key.dir(home);
    if !dir.is_dir() {
        bail!("{key} is not in the store");
    }
    fs::create_dir_all(home.archive())?;
    let final_path = key.archive_file(home);
    let tmp = final_path.with_extension("tmp");
    {
        let file = fs::File::create(&tmp).with_context(|| format!("cannot create {}", tmp.display()))?;
        let mut tar = tar::Builder::new(GzEncoder::new(file, Compression::default()));
        tar.append_dir_all(".", &dir)?;
        tar.into_inner()?.finish()?; // finish the gzip stream: without this, the file is truncated
    }
    fs::rename(&tmp, &final_path)?;
    // move it out of the store in one step, then delete: a kill half way must not leave a pod that looks complete
    let trash = home.incoming().join(format!("trash-{key}-{}", std::process::id()));
    fs::create_dir_all(home.incoming())?;
    let _ = fs::remove_dir_all(&trash);
    fs::rename(&dir, &trash)?;
    fs::remove_dir_all(&trash)?;
    remove_empty_parents(home, key)?;
    Ok(fs::metadata(&final_path)?.len())
}


/// unpack an archived pod back into the store, then delete the archive
pub fn restore_pod(home: &Home, key: &PodKey) -> Result<()> {
    let archive = key.archive_file(home);
    if key.dir(home).join(pod::MANIFEST).exists() {
        return Ok(());  // already there
    }
    if !archive.exists() {
        bail!("{key} has no archive (it may have been purged); run `univenv sync` to reinstall it");
    }
    let tmp = home.incoming().join(format!("restore-{key}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    tar::Archive::new(GzDecoder::new(fs::File::open(&archive)?)).unpack(&tmp)?;
    let dir = key.dir(home);
    fs::create_dir_all(dir.parent().unwrap())?;
    if dir.exists() {
        fs::remove_dir_all(&dir)?; // no manifest: what is left of an interrupted delete
    }
    fs::rename(&tmp, &dir)?;
    fs::remove_file(&archive)?;
    pod::touch(home, key)?;  // restored because someone needs it: do not archive it again tomorrow
   Ok(()) 
}


/// every archive: (key, compressed size, unix time it was archived)
pub fn list_archives(home: &Home) -> Result<Vec<(PodKey, u64, i64)>> {
    let mut out = Vec::new();
    if !home.archive().exists() {
        return Ok(out);
    }
    for e in fs::read_dir(home.archive())? {
        let p = e?.path();
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        if let Some(key) = name.strip_suffix(".tar.gz").and_then(PodKey::parse) {
            let md = fs::metadata(&p)?;
            let when = md.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64;
            out.push((key, md.len(), when));
        }
    }
    out.sort();
    Ok(out)
}


/// delete archives older than `older_than_days`. Returns what was deleted
pub fn purge(home: &Home, older_than_days: u64, now: i64) -> Result<Vec<(PodKey, u64)>> {
    let mut gone = Vec::new();
    for (key, size, when) in list_archives(home)? {
        // a huge number of days means "keep", not (after wrapping round) "delete everything"
        if now - when >= i64::try_from(older_than_days).unwrap_or(i64::MAX).saturating_mul(DAY) {
            fs::remove_file(key.archive_file(home))?;
            let _ = fs::remove_file(key.marker(home));
            gone.push((key, size));
        }
    }
    Ok(gone)
}

/// after deleting store/name/version/tag, delete store/name/version and store/name if empty
fn remove_empty_parents(home: &Home, key: &PodKey) -> Result<()> {
    for dir in [home.store().join(&key.name).join(&key.version), home.store().join(&key.name)] {
        if fs::read_dir(&dir).map(|mut d| d.next().is_none()).unwrap_or(false) {
            fs::remove_dir(&dir)?;
        }
    }
    Ok(())
}

/// the unix time `days` days ago (handy in tests)
pub fn days_ago(days: i64) -> i64 {
    unix_now() - days * DAY
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::distinfo::scan_site;
    use crate::testutil::{fake_dist, temp_dir};
    use std::time::{Duration, UNIX_EPOCH};

    fn setup(tag: &str) -> (Home, PodKey) {
        let home = Home {
            root: temp_dir(tag)
        };
        home.init().unwrap();
        let site = temp_dir(&format!("{tag}_site"));
        fake_dist(&site, "old", "1.0", "py3-none-any", &[("old/__init__.py", "print('hi')\n")], & []);
        let (dists, _) = scan_site(&site).unwrap();
        let (key, _) = pod::import_dist(&home, &site, &dists[0], "3.14").unwrap();
        (home, key)
    }

    fn set_last_used(home: &Home, key: &PodKey, unix: i64) {
        pod::touch(home, key).unwrap();
        let f = fs::File::options().append(true).open(key.marker(home)).unwrap();
        f.set_modified(UNIX_EPOCH + Duration::from_secs(unix as u64)).unwrap();
        // the manifest's `created` would otherwise count as a later use
        let mut m = Manifest::load(&key.dir(home)).unwrap();
        m.created = unix;
        fs::write(key.dir(home).join(pod::MANIFEST), toml::to_string(&m).unwrap()).unwrap();
    }

    #[test]
    fn plan_warns_then_archives() {
        let (home, key) =  setup("gc_plan");
        let cfg = Config::default();
        assert!(plan(&home, &cfg, unix_now()).unwrap().warn.is_empty());
        set_last_used(&home, &key, days_ago(26));
        let p = plan(&home, &cfg, unix_now()).unwrap();
        assert_eq!((p.warn.len(), p.archive.len()), (1, 0));
        assert_eq!(p.warn[0].idle_days, 26);
        set_last_used(&home, &key, days_ago(31));
        let p = plan(&home, &cfg, unix_now()).unwrap();
        assert_eq!((p.warn.len(), p.archive.len()), (0, 1));
    }

    #[test]
    fn archive_restore_purge() {
        let (home, key) =  setup("gc_arch");
        let size = archive_pod(&home, &key).unwrap();
        assert!(size > 0);
        assert!(!key.dir(&home).exists());
        assert!(!home.store().join("old").exists(), "empty parent folders are tidied away");
        assert_eq!(list_archives(&home).unwrap().len(), 1);
        restore_pod(&home, &key).unwrap();
        assert_eq!(fs::read_to_string(key.dir(&home).join("old/__init__.py")).unwrap(), "print('hi')\n");
        assert!(!key.archive_file(&home).exists());
        archive_pod(&home, &key).unwrap();
        assert!(purge(&home, 30, unix_now()).unwrap().is_empty(), "a fresh archive is kept");
        assert_eq!(purge(&home,0, unix_now()).unwrap().len(), 1);
        assert!(restore_pod(&home, & key).is_err());
    }
}