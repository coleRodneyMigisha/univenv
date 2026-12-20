// Shared helpers for the univenv day checks (copied into your tests/ folder by check_day.sh).
#![allow(dead_code)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A fresh, empty folder for one check.
pub fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("univenv_check_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// The folder of fake wheels shipped with the package (check_day.sh sets this variable).
pub fn wheels() -> PathBuf {
    PathBuf::from(std::env::var("UNIVENV_CHECK_WHEELS").expect("run the checks with check_day.sh"))
}

/// A univenv home whose uv only looks at the fake wheels (never the internet, never your cache).
pub fn check_home(tag: &str) -> PathBuf {
    let home = temp_dir(&format!("{tag}_home"));
    fs::write(home.join("config.toml"),
              format!("uv_args = [\"--no-index\", \"--find-links\", \"{}\"]\n", wheels().display())).unwrap();
    home
}

/// Run the univenv binary with UNIVENV_HOME = `home`, in folder `cwd`. Returns (success, output).
pub fn univenv(home: &Path, cwd: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_univenv"))
        .args(args).current_dir(cwd).env("UNIVENV_HOME", home)
        .output().expect("run univenv");
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// Run a program; returns (success, stdout + stderr).
pub fn run(cmd: &Path, args: &[&str], home: &Path) -> (bool, String) {
    let out = Command::new(cmd).args(args).env("UNIVENV_HOME", home).current_dir(std::env::temp_dir())
        .output().expect("run");
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// Write a fake installed package into `site` (files + dist-info with METADATA, WHEEL, RECORD).
pub fn fake_dist(site: &Path, name: &str, version: &str, tag: &str, files: &[(&str, &str)]) {
    let di = format!("{name}-{version}.dist-info");
    fs::create_dir_all(site.join(&di)).unwrap();
    let mut record = String::new();
    for (rel, body) in files {
        let p = site.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, body).unwrap();
        record.push_str(&format!("{rel},,{}\n", body.len()));
    }
    fs::write(site.join(&di).join("METADATA"), format!("Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n\nbody\n")).unwrap();
    fs::write(site.join(&di).join("WHEEL"), format!("Wheel-Version: 1.0\nTag: {tag}\n")).unwrap();
    record.push_str(&format!("{di}/METADATA,,\n{di}/WHEEL,,\n{di}/RECORD,,\n"));
    fs::write(site.join(&di).join("RECORD"), record).unwrap();
}

/// Make the modification time of `path` `days` days in the past.
pub fn age(path: &Path, days: u64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
    fs::File::options().append(true).open(path).unwrap().set_modified(t).unwrap();
}

// ---- part 2 helpers ---------------------------------------------------------------------------

/// The tiny made-up npm packages shipped with part 2 (check_night.sh sets this variable).
pub fn npm_fixture(name: &str) -> PathBuf {
    PathBuf::from(std::env::var("UNIVENV_CHECK_NPM").expect("run the checks with check_night.sh")).join(format!("{name}-1.0.0.tgz"))
}

/// A minimal Rust project (no dependencies) with a fake build in target/.
pub fn fake_rust_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("target/debug")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"fake\"\nversion = \"0.1.0\"\nedition = \"2024\"\n").unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("target/debug/fake"), vec![0u8; 50_000]).unwrap();
    fs::write(dir.join("target/debug/.cargo-lock"), "").unwrap();
}

/// Make every file under `dir` look `days` days old (as if nobody touched the project).
pub fn age_all(dir: &Path, days: u64) {
    for e in walk(dir) {
        age(&e, days);
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() { out.extend(walk(&p)); } else if p.is_file() { out.push(p); }
        }
    }
    out
}

// ---- part 3 helpers (Java) ---------------------------------------------------------------------

/// A univenv home for the Java checks: its own Coursier cache, made of hard links to the package's
/// offline cache (no copy, no download), so a check can never change your ~/univenv.
pub fn java_home(tag: &str) -> PathBuf {
    let home = check_home(tag);
    let src = std::env::var("UNIVENV_CHECK_COURSIER_CACHE").expect("run the checks with check_night.sh");
    let ok = Command::new("cp").args(["-al", &src]).arg(home.join("coursier-cache")).status().unwrap().success();
    assert!(ok, "could not link the offline Coursier cache");
    home
}

/// The inode of a file: two paths with the same inode are the same bytes on disk.
pub fn inode(p: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(p).unwrap_or_else(|_| panic!("{} is missing", p.display())).ino()
}

pub const TOMLJ: &str = "org.tomlj:tomlj:2.2.0";
pub const JUNIT: &str = "org.junit.platform:junit-platform-console-standalone:6.1.3";
