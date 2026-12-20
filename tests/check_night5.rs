//! Night 5: `univenv start` from templates.
mod common;
use common::*;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::io::Write;

/// Two small templates in the check home: one Python (with a fake package), one Rust.
fn templates(home: &Path) {
    let py = home.join("templates/python/basic");
    fs::create_dir_all(py.join("src/{{module}}")).unwrap();
    fs::write(py.join("template.toml"), "description = \"basic python\"\nnext_steps = \"run {{module}}\"\n\n[[part]]\ndir = \".\"\nlanguage = \"python\"\npackages = [\"demo-a\", \"not-available-anywhere\"]\n").unwrap();
    fs::write(py.join("src/{{module}}/__init__.py"), "NAME = \"{{name}}\"\n").unwrap();
    fs::write(py.join("README.md"), "# {{name}} by {{author}}, {{year}}\n").unwrap();
    let rs = home.join("templates/rust/basic");
    fs::create_dir_all(rs.join("src")).unwrap();
    fs::write(rs.join("template.toml"), "description = \"basic rust\"\n\n[[part]]\ndir = \".\"\nlanguage = \"rust\"\npackages = []\n").unwrap();
    fs::write(rs.join("Cargo.toml"), "[package]\nname = \"{{package}}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n").unwrap();
    fs::write(rs.join("src/main.rs"), "fn main() { println!(\"{{name}}\"); }\n").unwrap();
}

#[test]
fn night5_python_part_offline() {
    let home = check_home("n5");
    templates(&home);
    let dir = temp_dir("n5").join("Leaf Counter");
    fs::create_dir_all(&dir).unwrap();
    let (ok, out) = univenv(&home, &dir, &["start", "--template", "python/basic"]);
    assert!(ok, "{out}");
    assert!(out.contains("1 of 2 packages installed") && out.contains("univenv sync --online"), "{out}");
    assert_eq!(fs::read_to_string(dir.join("src/leaf_counter/__init__.py")).unwrap(), "NAME = \"Leaf Counter\"\n");
    assert!(dir.join(".git").is_dir() && dir.join(".venv/pyvenv.cfg").exists());
    let toml = fs::read_to_string(dir.join("univenv.toml")).unwrap();
    assert!(toml.contains("demo-a") && toml.contains("not-available-anywhere"), "missing packages stay listed: {toml}");
    assert!(out.contains("run leaf_counter"), "next steps are rendered: {out}");
}

#[test]
fn night5_menu_and_rules() {
    let home = check_home("n5m");
    templates(&home);
    let dir = temp_dir("n5menu");
    let mut child = Command::new(env!("CARGO_BIN_EXE_univenv")).arg("start").current_dir(&dir).env("UNIVENV_HOME", &home)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"7\n2\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("from 1 to 2") && text.contains("rust/basic"), "{text}");
    assert!(fs::read_to_string(dir.join("Cargo.toml")).unwrap().contains(&format!("name = \"{}\"", dir.file_name().unwrap().to_string_lossy().replace('_', "-"))));
    let (ok, out) = univenv(&home, &dir, &["start", "--template", "rust/basic"]);
    assert!(!ok && out.contains("not empty"), "{out}");
    let (ok, out) = univenv(&home, &dir, &["start", "--template", "rust/basic", "--force"]);
    assert!(ok && out.contains("kept as they were"), "{out}");
}
