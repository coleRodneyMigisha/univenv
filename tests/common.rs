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
