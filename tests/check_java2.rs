//! Part 3, night 2: building and running Java, dormancy, the template, univenv 2.1.
mod common;
use common::*;
use std::fs;

fn java_project(home: &std::path::Path, tag: &str) -> std::path::PathBuf {
    // The java/app template from the package, used through `univenv start`.
    let templates = std::path::PathBuf::from(std::env::var("UNIVENV_CHECK_TEMPLATES").expect("scripts/check.sh"));
    let dest = home.join("templates/java/app");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    let ok = std::process::Command::new("cp").args(["-r"]).arg(templates.join("java/app")).arg(&dest).status().unwrap().success();
    assert!(ok);
    let d = temp_dir(tag).join("Hello Java");
    fs::create_dir_all(&d).unwrap();
    let (ok, out) = univenv(home, &d, &["start", "--template", "java/app"]);
    assert!(ok, "univenv start --template java/app failed: {out}");
    d
}

#[test]
fn night2_start_run_test() {
    let home = java_home("p3n2");
    let d = java_project(&home, "p3n2_run");
    assert!(d.join("src/main/java/hello_java/Main.java").is_file(), "the template's {{{{module}}}} folder");
    let (ok, out) = univenv(&home, &d, &["run", "Kampala"]);
    assert!(ok && out.contains("Hello, Kampala!"), "univenv run: {out}");
    let (ok, out) = univenv(&home, &d, &["test"]);
    assert!(ok && out.contains("1 tests successful"), "univenv test: {out}");
}

#[test]
fn night2_idle_project_is_cleaned_and_restored() {
    let home = java_home("p3n2g");
    let d = java_project(&home, "p3n2_gc");
    univenv(&home, &d, &["run"]);
    // 40 days without use: every file AND folder (univenv reads the last build from out/classes,
    // a folder), as if nobody had touched the project since.
    for e in walk(&d) {
        let ok = std::process::Command::new("touch").args(["-h", "-d", "40 days ago"]).arg(&e).status().unwrap().success();
        assert!(ok);
    }
    let (ok, out) = univenv(&home, &d, &["gc", "--quiet"]);
    assert!(ok && out.contains("cleaned:") && !d.join("out").exists(), "an idle Java project loses out/: {out}");
    fs::remove_dir_all(d.join("lib")).unwrap();
    let (ok, out) = univenv(&home, &d, &["restore"]);
    assert!(ok && d.join("lib").read_dir().unwrap().count() > 0, "restore brings lib/ back: {out}");
    let (ok, out) = univenv(&home, &d, &["stats"]);
    assert!(ok && out.contains("java") && out.contains("jar store"), "stats has a java line: {out}");
}

fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for e in fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if p.is_dir() {
            v.extend(walk(&p));
        }
        v.push(p);
    }
    v
}

#[test]
fn night2_version_and_readme() {
    let home = check_home("p3n2v");
    let (_, v) = univenv(&home, &home, &["--version"]);
    assert!(v.contains(" 2.1") || v.contains(" 2.2"), "version should be 2.1.x (2.2.x after night 3): {v}");
    let (_, help) = univenv(&home, &home, &["--help"]);
    assert!(help.contains("run") && help.contains("test"), "run and test in --help");
    let readme = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    let text = fs::read_to_string(&readme).expect("README.md");
    assert!(text.contains("jars.toml") && text.contains("Coursier"), "README.md should explain Java (jars.toml, Coursier)");
}
