//! Night 6: saving templates, and the sample templates.
mod common;
use common::*;
use std::fs;

#[test]
fn night6_save_a_project_as_a_template() {
    let home = check_home("n6");
    let src = temp_dir("n6src").join("crop_doctor");
    fs::create_dir_all(src.join("src/crop_doctor")).unwrap();
    fs::create_dir_all(src.join("data/raw")).unwrap();
    fs::write(src.join("requirements.txt"), "demo-a\n").unwrap();
    fs::write(src.join("src/crop_doctor/train.py"), "from crop_doctor import data\n").unwrap();
    fs::write(src.join("data/raw/train.csv"), "x\n1\n").unwrap();
    fs::write(src.join(".env"), "KEY=secret\n").unwrap();
    let (ok, out) = univenv(&home, &src, &["template", "save", "python/ml-mine", "--description", "my ML layout"]);
    assert!(ok && out.contains("left out") && out.contains("renamed"), "{out}");
    let t = home.join("templates/python/ml-mine");
    assert_eq!(fs::read_to_string(t.join("src/{{module}}/train.py")).unwrap(), "from {{module}} import data\n");
    assert!(t.join("data/raw/.gitkeep").exists() && !t.join(".env").exists() && !t.join("data/raw/train.csv").exists());
    let (_, out) = univenv(&home, &src, &["template", "list"]);
    assert!(out.contains("python/ml-mine") && out.contains("my ML layout"), "{out}");
    let (ok, _) = univenv(&home, &src, &["template", "save", "python/ml-mine"]);
    assert!(!ok, "saving over an existing template needs --force");
    let new = temp_dir("n6new").join("Bean Rust");
    fs::create_dir_all(&new).unwrap();
    let (ok, out) = univenv(&home, &new, &["start", "--template", "python/ml-mine"]);
    assert!(ok && out.contains("1 of 1 packages installed"), "{out}");
    assert!(new.join("src/bean_rust/train.py").exists());
}

#[test]
fn night6_samples_all_load() {
    let home = check_home("n6s");
    let samples = std::path::PathBuf::from(std::env::var("UNIVENV_CHECK_TEMPLATES").expect("run with check_night.sh"));
    copy_dir(&samples, &home.join("templates"));
    let (ok, out) = univenv(&home, &home, &["template", "list"]);
    assert!(ok && !out.contains("BROKEN"), "{out}");
    for id in ["python/app", "python/ml-train", "python/competition", "python/fastapi", "javascript/react-vite",
               "javascript/express", "web/fullstack", "rust/app"] {
        assert!(out.contains(id), "sample {id} missing:\n{out}");
    }
    let (ok, _) = univenv(&home, &home, &["init"]);
    assert!(ok);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { copy_dir(&p, &to.join(e.file_name())); } else { fs::copy(&p, to.join(e.file_name())).unwrap(); }
    }
}
