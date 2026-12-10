//! test helpers: temporary folders and fake installed packages (no internet, no pip needed)


use std::fs;
use std::path::{Path, PathBuf};


/// a fresh, empty folder for one test
pub fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("univenv_test_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// write a fake installed package into `site`, exactly like pip would: the files, plus a NAME-VERSION.dist-info folder with METADATA, WHEEL and RECORD (sizes, no hashes)
/// `scripts` are (name, body) pairs written to `site/bin/` and recorded as "bin/NAME"
pub fn fake_dist(site: &Path, name: &str, version: &str, tag: &str, files: &[(&str, &str)], scripts: &[(&str, &str)]) {
    let di_name = format!("{}-{}.dist-info", name.replace('-', "_"), version);
    let di = site.join(&di_name);
    fs::create_dir_all(&di).unwrap();
    let mut record = String::new();
    let mut add = |rel: &str, body:&str| {
        let p = site.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, body).unwrap();
        record.push_str(&format!("{rel},,{}\n", body.len()));
    };
    for (rel, body) in files {
        add(rel, body);
    }
    for (script, body) in scripts {
        add(&format!("bin/{script}"), body);
    }
    add(&format!("{di_name}/METADATA"), &format!("Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n\nA fake package.\n"));
    add(&format!("{di_name}/WHEEL"), &format!("Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: {tag}\n"));
    record.push_str(&format!("{di_name}/RECORD,,\n"));
    fs::write(di.join("RECORD"), record).unwrap();
}