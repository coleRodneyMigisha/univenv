//! Java projects: the libraries (jars) a project uses, each stored once.
//!
//!   jars.toml     what the project wants: `"group:artifact" = "version"` under [deps] and [test]
//!   jars.lock     what that resolved to: every jar, with its scope and sha256 (written by univenv)
//!   lib/          the jars, as hard links into the store, so `javac -cp "lib/*"` just works
//!   ~/univenv/jars/<group>/<artifact>/<version>/<file>.jar     the store: every jar once
//!
//! Coursier (`cs`) does the hard part, deciding WHICH versions (a library's own dependencies, and
//! theirs, from Maven's POM files), and downloads into its cache. univenv does the rest: the store,
//! the lock, lib/, dormancy, and running `javac`/`java` with the right classpath.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

use crate::home::{Home, write_atomic};

pub const FILE: &str = "jars.toml";
pub const LOCK: &str = "jars.lock";

/// jars.toml: what the project asks for. BTreeMap keeps the entries sorted, so the file never
/// changes just because they were added in a different order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JarsFile {
    /// The class `univenv run` starts, e.g. "maktaba.Main".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    #[serde(default)]
    pub deps: BTreeMap<String, String>,
    #[serde(default)]
    pub test: BTreeMap<String, String>,
}

/// One Maven coordinate: org.xerial:sqlite-jdbc:3.54.1.0
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Coord {
    pub group: String,
    pub artifact: String,
    pub version: String,
}

impl Coord {
    /// "group:artifact:version"; anything else is an error that says what is expected.
    pub fn parse(s: &str) -> Result<Coord> {
        let parts: Vec<&str> = s.trim().split(':').collect();
        match parts.as_slice() {
            // each part names a folder in the store and is an argument to Coursier
            [g, a, v] if [g, a, v].iter().all(|p| crate::names::plain_name(p) && !p.starts_with(['-', '.'])) => {
                Ok(Coord { group: g.to_string(), artifact: a.to_string(), version: v.to_string() })
            }
            _ => bail!("{s:?} is not group:artifact:version (e.g. org.xerial:sqlite-jdbc:3.54.1.0)"),
        }
    }

    pub fn key(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }
}

impl std::fmt::Display for Coord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.artifact, self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Locked {
    pub coord: String,
    pub file: String,
    /// "main" (needed to run) or "test" (only for the tests).
    pub scope: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    /// sha256 of the jars.toml this was resolved from: when jars.toml changes, sync resolves again.
    pub source: String,
    #[serde(default)]
    pub jar: Vec<Locked>,
}

impl Lock {
    pub fn files(&self, with_test: bool) -> Vec<&str> {
        self.jar.iter().filter(|j| with_test || j.scope == "main").map(|j| j.file.as_str()).collect()
    }
}

pub fn load(dir: &Path) -> Result<JarsFile> {
    let p = dir.join(FILE);
    toml::from_str(&fs::read_to_string(&p).with_context(|| format!("no {} in {}", FILE, dir.display()))?)
        .with_context(|| format!("bad TOML in {}", p.display()))
}

pub fn save(dir: &Path, f: &JarsFile) -> Result<()> {
    let head = "# The libraries this Java project uses. `univenv add group:artifact:version [--test]` edits\n\
                # this file; after editing it by hand, run `univenv sync`.\n";
    write_atomic(&dir.join(FILE), &format!("{head}{}", toml::to_string(f)?))
}

pub fn load_lock(dir: &Path) -> Result<Option<Lock>> {
    let p = dir.join(LOCK);
    if !p.exists() {
        return Ok(None);
    }
    let lock: Lock = toml::from_str(&fs::read_to_string(&p)?).with_context(|| format!("bad TOML in {}", p.display()))?;
    // the lock comes with the project, so a cloned one can say anything
    for j in &lock.jar {
        Coord::parse(&j.coord)?;
        if !crate::names::plain_name(&j.file) || !j.file.ends_with(".jar") {
            bail!("{}: {:?} is not a jar file name", p.display(), j.file);
        }
    }
    Ok(Some(lock))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn file_sha256(p: &Path) -> Result<String> {
    Ok(sha256_hex(&fs::read(p).with_context(|| format!("cannot read {}", p.display()))?))
}

// ---------- Coursier ----------

/// Which Coursier to run: $UNIVENV_CS, else ~/univenv/coursier/cs (installed on night 1), else `cs`.
pub fn cs_program(home: &Home) -> PathBuf {
    if let Some(p) = std::env::var_os("UNIVENV_CS").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let own = home.root.join("coursier").join("cs");
    if own.is_file() { own } else { PathBuf::from("cs") }
}

pub fn cs_cache(home: &Home) -> PathBuf {
    home.root.join("coursier-cache")
}

/// The arguments for one `cs fetch`: univenv's cache, offline unless --online. (Pure: unit-tested.)
pub fn cs_args(home: &Home, coords: &[String], online: bool, intransitive: bool) -> Vec<String> {
    let mut v = vec!["fetch".to_string(), "--cache".into(), cs_cache(home).display().to_string()];
    if !online {
        v.push("--mode".into());
        v.push("offline".into());
    }
    if intransitive {
        v.push("--intransitive".into());
    }
    v.extend(coords.iter().cloned());
    v
}

/// The coordinate of a jar from where Coursier keeps it:
/// .../maven2/org/xerial/sqlite-jdbc/3.54.1.0/sqlite-jdbc-3.54.1.0.jar -> org.xerial:sqlite-jdbc:3.54.1.0
/// (Maven's layout: the group's dots become folders, then artifact, then version, then the file.)
pub fn coord_of_path(path: &Path) -> Option<Coord> {
    let parts: Vec<String> = path.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let start = parts.iter().rposition(|p| p == "maven2")? + 1;
    let rest = &parts[start..];
    if rest.len() < 4 {
        return None;
    }
    let n = rest.len();
    Some(Coord { group: rest[..n - 3].join("."), artifact: rest[n - 3].clone(), version: rest[n - 2].clone() })
}

/// Ask Coursier for these coordinates and everything they depend on. Returns each jar's coordinate
/// and the file in Coursier's cache.
pub fn fetch(home: &Home, coords: &[String], online: bool, intransitive: bool) -> Result<Vec<(Coord, PathBuf)>> {
    if coords.is_empty() {
        return Ok(Vec::new());
    }
    let program = cs_program(home);
    let out = Command::new(&program)
        .args(cs_args(home, coords, online, intransitive))
        .output()
        .with_context(|| format!("cannot run Coursier ({}); is it installed? (night 1, part 1)", program.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if online { "" } else { "\n(offline: only what is in ~/univenv/coursier-cache can be used; add --online to download)" };
        bail!("Coursier could not resolve {}:\n{}{hint}", coords.join(" "), err.trim());
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let p = PathBuf::from(l.trim());
            let c = coord_of_path(&p).with_context(|| format!("cannot tell which library {l} is"))?;
            Ok((c, p))
        })
        .collect()
}

// ---------- The store ----------

pub fn store(home: &Home) -> PathBuf {
    home.root.join("jars")
}

pub fn store_path(home: &Home, c: &Coord, file: &str) -> PathBuf {
    store(home).join(&c.group).join(&c.artifact).join(&c.version).join(file)
}

/// A hard link if both are on the same disk (no extra space), else a copy.
fn link_or_copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::hard_link(from, to).is_err() {
        // Never copy INTO a file that is already there: it may be a hard link to a jar in the store or in
        // Coursier's cache, and every project sharing it would get the new bytes. Copy beside, then rename.
        let tmp = to.with_extension(format!("tmp-univenv-{}", std::process::id()));
        let _ = fs::remove_file(&tmp);
        fs::copy(from, &tmp).and_then(|_| fs::rename(&tmp, to))
            .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
    }
    Ok(())
}

/// Put a jar from Coursier's cache into the store (once), and return its place there.
pub fn put_in_store(home: &Home, c: &Coord, cached: &Path) -> Result<PathBuf> {
    let file = cached.file_name().context("jar without a file name")?.to_string_lossy().into_owned();
    let dest = store_path(home, c, &file);
    if !dest.exists() {
        link_or_copy(cached, &dest)?;
    }
    Ok(dest)
}

fn coords_of(map: &BTreeMap<String, String>) -> Vec<String> {
    map.iter().map(|(k, v)| format!("{k}:{v}")).collect()
}

/// Resolve jars.toml: main dependencies first, then main + test together; a jar that only the
/// second list has is test-only. Every jar goes into the store; the result is the new lock.
pub fn resolve(home: &Home, dir: &Path, f: &JarsFile, online: bool) -> Result<Lock> {
    for c in coords_of(&f.deps).iter().chain(coords_of(&f.test).iter()) {
        Coord::parse(c)?;
    }
    let main = fetch(home, &coords_of(&f.deps), online, false)?;
    let mut both = coords_of(&f.deps);
    both.extend(coords_of(&f.test));
    let all = fetch(home, &both, online, false)?;
    let mut jar = Vec::new();
    for (c, cached) in &all {
        let stored = put_in_store(home, c, cached)?;
        jar.push(Locked {
            coord: c.to_string(),
            file: stored.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            scope: if main.iter().any(|(m, _)| m == c) { "main".into() } else { "test".into() },
            sha256: file_sha256(&stored)?,
        });
    }
    jar.sort_by(|a, b| a.coord.cmp(&b.coord));
    Ok(Lock { source: file_sha256(&dir.join(FILE))?, jar })
}

/// univenv empties lib/ and out/, so neither may be a link to somebody else's folder
fn not_a_link(p: &Path) -> Result<()> {
    if p.is_symlink() {
        bail!("{} is a link: univenv deletes files in it, so it must be a real folder", p.display());
    }
    Ok(())
}

/// Make lib/ hold exactly the locked jars, as links into the store. Any other .jar in lib/ is
/// removed: lib/ belongs to univenv. Returns how many jars are linked.
pub fn link_lib(home: &Home, dir: &Path, lock: &Lock) -> Result<usize> {
    let lib = dir.join("lib");
    not_a_link(&lib)?;
    fs::create_dir_all(&lib)?;
    for e in fs::read_dir(&lib)? {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == "jar") {
            fs::remove_file(&p)?;
        }
    }
    for j in &lock.jar {
        let c = Coord::parse(&j.coord)?;
        link_or_copy(&store_path(home, &c, &j.file), &lib.join(&j.file))?;
    }
    Ok(lock.jar.len())
}

#[derive(Debug, Default)]
pub struct SyncReport {
    pub resolved: bool,
    pub fetched: Vec<String>,
    pub linked: usize,
}

/// Make lib/ match jars.toml. If jars.toml changed since the lock was written, resolve again;
/// otherwise rebuild lib/ from the lock, fetching (offline) any jar the store has lost, and check
/// every jar's sha256 against the lock.
pub fn sync(home: &Home, dir: &Path, online: bool) -> Result<SyncReport> {
    let f = load(dir)?;
    let mut report = SyncReport::default();
    let current = file_sha256(&dir.join(FILE))?;
    let lock = match load_lock(dir)? {
        Some(l) if l.source == current => l,
        _ => {
            report.resolved = true;
            let l = resolve(home, dir, &f, online)?;
            write_atomic(&dir.join(LOCK), &toml::to_string(&l)?)?;
            l
        }
    };
    for j in &lock.jar {
        let c = Coord::parse(&j.coord)?;
        let stored = store_path(home, &c, &j.file);
        if !stored.exists() {
            for (got, cached) in fetch(home, std::slice::from_ref(&j.coord), online, true)? {
                put_in_store(home, &got, &cached)?;
            }
            report.fetched.push(j.coord.clone());
        }
        let actual = file_sha256(&stored)?;
        if actual != j.sha256 {
            bail!("{} in the store does not match {LOCK} (sha256 {actual}, expected {}); delete it and run `univenv sync`",
                  stored.display(), j.sha256);
        }
    }
    report.linked = link_lib(home, dir, &lock)?;
    Ok(report)
}

/// Add (or change the version of) dependencies, then sync. A failed add leaves jars.toml as it was.
pub fn add(home: &Home, dir: &Path, coords: &[String], test: bool, online: bool) -> Result<SyncReport> {
    let old = load(dir)?;
    let mut f = old.clone();
    for s in coords {
        let c = Coord::parse(s)?;
        let (into, other) = if test { (&mut f.test, &mut f.deps) } else { (&mut f.deps, &mut f.test) };
        other.remove(&c.key());
        into.insert(c.key(), c.version.clone());
    }
    save(dir, &f)?;
    sync(home, dir, online).inspect_err(|_| {
        let _ = save(dir, &old);
    })
}

/// Remove a dependency by "group:artifact" or just "artifact". Returns false if it was not there.
pub fn remove(dir: &Path, name: &str) -> Result<bool> {
    let mut f = load(dir)?;
    let matches = |k: &String| k == name || k.rsplit(':').next() == Some(name);
    let before = f.deps.len() + f.test.len();
    f.deps.retain(|k, _| !matches(k));
    f.test.retain(|k, _| !matches(k));
    if f.deps.len() + f.test.len() == before {
        return Ok(false);
    }
    save(dir, &f)?;
    Ok(true)
}

// ---------- Building and running ----------

/// The classpath: the compiled classes, then the jars from the lock (main only, or main + test).
pub fn classpath(dir: &Path, lock: &Lock, classes: &[&str], with_test: bool) -> String {
    let mut parts: Vec<String> = classes.iter().map(|c| dir.join(c).display().to_string()).collect();
    parts.extend(lock.files(with_test).iter().map(|f| dir.join("lib").join(f).display().to_string()));
    parts.join(":")
}

fn java_sources(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "java"))
        .map(|e| e.into_path())
        .collect();
    v.sort();
    v
}

fn javac(dir: &Path, src: &str, out: &str, cp: &str) -> Result<()> {
    let sources = java_sources(&dir.join(src));
    if sources.is_empty() {
        bail!("no .java files under {}", dir.join(src).display());
    }
    not_a_link(&dir.join("out"))?;
    let out_dir = dir.join(out);
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir)?;
    }
    fs::create_dir_all(&out_dir)?;
    let status = Command::new("javac")
        .args(["-Xlint:all", "-Werror", "-d"])
        .arg(&out_dir)
        .arg("-cp")
        .arg(cp)
        .args(&sources)
        .status()
        .context("cannot run javac; is a JDK installed?")?;
    if !status.success() {
        bail!("javac failed (the errors are above)");
    }
    Ok(())
}

/// Compile src/main/java (and, for tests, src/test/java) with every warning an error.
pub fn compile(home: &Home, dir: &Path, with_test: bool) -> Result<Lock> {
    let held = home.lock()?; // only while lib/ and the store change, not while the program runs
    sync(home, dir, false)?;
    drop(held);
    let lock = load_lock(dir)?.unwrap_or_default();
    javac(dir, "src/main/java", "out/classes", &classpath(dir, &lock, &[], false))?;
    if with_test {
        javac(dir, "src/test/java", "out/test", &classpath(dir, &lock, &["out/classes"], true))?;
    }
    Ok(lock)
}

/// `univenv run`: compile, then start the `main` class from jars.toml with the given arguments.
pub fn run(home: &Home, dir: &Path, args: &[String]) -> Result<i32> {
    let main = load(dir)?.main.context("jars.toml has no `main = \"package.Class\"` line: which class should run?")?;
    let lock = compile(home, dir, false)?;
    let status = Command::new("java")
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg("-cp")
        .arg(classpath(dir, &lock, &["out/classes"], false))
        .arg(&main)
        .args(args)
        .status()?;
    Ok(status.code().unwrap_or(1))
}

/// `univenv test`: compile everything, then let JUnit's console launcher find and run the tests.
pub fn test(home: &Home, dir: &Path, args: &[String]) -> Result<i32> {
    let lock = compile(home, dir, true)?;
    let console = lock
        .jar
        .iter()
        .find(|j| j.coord.contains(":junit-platform-console-standalone:"))
        .context("no JUnit console in jars.toml: univenv add --test org.junit.platform:junit-platform-console-standalone:6.1.3")?;
    let others: Vec<&Locked> = lock.jar.iter().filter(|j| j.file != console.file).collect();
    let mut cp = vec![dir.join("out/classes").display().to_string(), dir.join("out/test").display().to_string()];
    cp.extend(others.iter().map(|j| dir.join("lib").join(&j.file).display().to_string()));
    let status = Command::new("java")
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg("-jar")
        .arg(dir.join("lib").join(&console.file))
        .args(["execute", "--class-path"])
        .arg(cp.join(":"))
        .arg("--scan-class-path")
        .arg(dir.join("out/test"))
        .args(["--disable-banner", "--details=summary", "--details-theme=ascii"])
        .args(args)
        .status()?;
    Ok(status.code().unwrap_or(1))
}

/// A new Java project: an empty jars.toml (refuses to overwrite one) and lib/.
pub fn new_project(dir: &Path, main: Option<String>) -> Result<()> {
    if dir.join(FILE).exists() {
        bail!("{} already has a {FILE}", dir.display());
    }
    save(dir, &JarsFile { main, ..Default::default() })?;
    fs::create_dir_all(dir.join("lib"))?;
    Ok(())
}

/// Store statistics: (jars, bytes). Each jar is on disk once, whatever number of projects link it.
pub fn store_stats(home: &Home) -> (usize, u64) {
    let (mut n, mut bytes) = (0, 0);
    for e in WalkDir::new(store(home)).into_iter().filter_map(|e| e.ok()) {
        if let (true, Ok(m)) = (e.file_type().is_file(), e.metadata()) {
            n += 1;
            bytes += m.len();
        }
    }
    (n, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    #[test]
    fn coordinates() {
        let c = Coord::parse("org.xerial:sqlite-jdbc:3.54.1.0").unwrap();
        assert_eq!((c.group.as_str(), c.artifact.as_str(), c.key().as_str()), ("org.xerial", "sqlite-jdbc", "org.xerial:sqlite-jdbc"));
        assert!(Coord::parse("sqlite-jdbc").is_err());
        assert!(Coord::parse("a::1").is_err());
        let p = Path::new("/c/https/repo1.maven.org/maven2/org/junit/platform/junit-platform-commons/6.1.3/junit-platform-commons-6.1.3.jar");
        assert_eq!(coord_of_path(p).unwrap().to_string(), "org.junit.platform:junit-platform-commons:6.1.3");
        assert_eq!(coord_of_path(Path::new("/tmp/x.jar")), None);
    }

    #[test]
    fn coursier_arguments() {
        let home = Home { root: PathBuf::from("/u") };
        let a = cs_args(&home, &["g:a:1".into()], false, true);
        assert_eq!(a, ["fetch", "--cache", "/u/coursier-cache", "--mode", "offline", "--intransitive", "g:a:1"]);
        assert!(!cs_args(&home, &[], true, false).contains(&"offline".to_string()));
    }

    #[test]
    fn jars_file_round_trip_and_remove() {
        let d = temp_dir("jars");
        new_project(&d, Some("app.Main".into())).unwrap();
        assert!(new_project(&d, None).is_err(), "never overwrite a jars.toml");
        let mut f = load(&d).unwrap();
        f.deps.insert("org.tomlj:tomlj".into(), "2.2.0".into());
        f.test.insert("org.junit.platform:junit-platform-console-standalone".into(), "6.1.3".into());
        save(&d, &f).unwrap();
        assert_eq!(load(&d).unwrap(), f);
        assert!(fs::read_to_string(d.join(FILE)).unwrap().starts_with("# The libraries"));
        assert!(remove(&d, "tomlj").unwrap());
        assert!(!remove(&d, "tomlj").unwrap());
        assert!(load(&d).unwrap().deps.is_empty());
    }

    #[test]
    fn classpath_order() {
        let lock = Lock {
            source: String::new(),
            jar: vec![
                Locked { coord: "a:b:1".into(), file: "b-1.jar".into(), scope: "main".into(), sha256: String::new() },
                Locked { coord: "a:t:1".into(), file: "t-1.jar".into(), scope: "test".into(), sha256: String::new() },
            ],
        };
        let d = Path::new("/p");
        assert_eq!(classpath(d, &lock, &["out/classes"], false), "/p/out/classes:/p/lib/b-1.jar");
        assert_eq!(classpath(d, &lock, &[], true), "/p/lib/b-1.jar:/p/lib/t-1.jar");
    }
}
