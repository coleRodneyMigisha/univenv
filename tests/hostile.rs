// Hostile inputs and interrupted runs. Self-contained: needs only python3 (no fixtures, no uv network).
mod common;
use common::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|_| "<gone>".into())
}

/// A home and a work folder.
fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let base = temp_dir(&format!("hostile_{tag}"));
    let (home, work) = (base.join("home"), base.join("work"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    (home, work)
}

/// A real, empty venv and its site-packages.
fn venv(dir: &Path) -> PathBuf {
    let ok = Command::new("python3").args(["-m", "venv", "--without-pip"]).arg(dir).status().unwrap().success();
    assert!(ok);
    fs::read_dir(dir.join("lib")).unwrap().next().unwrap().unwrap().path().join("site-packages")
}

fn sha(text: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// fake_dist, plus extra RECORD lines
fn dist(site: &Path, name: &str, files: &[(&str, &str)], extra: &str) {
    fake_dist(site, name, "1.0", "py3-none-any", files);
    let record = site.join(format!("{name}-1.0.dist-info/RECORD"));
    fs::write(&record, read(&record) + extra).unwrap();
}

/// a pod written straight into the store
fn pod(home: &Path, name: &str, files: &[(&str, &str)]) {
    let dir = home.join(format!("store/{name}/1.0/any"));
    for (rel, body) in files {
        put(&dir.join(rel), body);
    }
    put(&dir.join("univenv-pod.toml"), &format!("name = \"{name}\"\nversion = \"1.0\"\ntag = \"any\"\nsize = 1\nfiles = 1\ncreated = 1\n"));
}

/// a project whose venv exists, with no requirements (sync then needs neither uv nor the network)
fn project(work: &Path, extra: &str) -> PathBuf {
    let dir = work.join("proj");
    venv(&dir.join(".venv"));
    put(&dir.join("univenv.toml"), &format!("python = \"3\"\n{extra}"));
    dir
}

// ---------- files a cloned folder controls ----------

#[test]
fn jars_lock_cannot_write_outside_lib() {
    let (home, work) = setup("jars");
    let dir = work.join("a/b");
    put(&work.join("victim"), "original\n");
    put(&dir.join("jars.toml"), "[deps]\n");
    put(&dir.join("victim"), "attacker\n");
    fs::create_dir_all(dir.join("x/y/1")).unwrap();
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::create_dir_all(home.join("jars")).unwrap();
    let cases = [
        // overwrite: the "store" path is the folder's own file, lib/ + "../../.." is the victim
        (format!("{}/x:y:1", dir.display()), "../../../victim".to_string(), sha(b"attacker\n")),
        // truncate: an absolute file name replaces both paths
        ("g:a:1".to_string(), work.join("victim").display().to_string(), sha(b"original\n")),
    ];
    for (coord, file, hash) in &cases {
        put(&dir.join("jars.lock"), &format!(
            "source = \"{}\"\n[[jar]]\ncoord = \"{coord}\"\nfile = \"{file}\"\nscope = \"main\"\nsha256 = \"{hash}\"\n", sha(b"[deps]\n")));
        let (ok, out) = univenv(&home, &dir, &["sync"]);
        assert_eq!(read(&work.join("victim")), "original\n", "{coord} {file}: {out}");
        assert!(!ok, "a hostile jars.lock was accepted: {out}");
    }
}

#[test]
fn two_jars_with_one_name_do_not_poison_the_store() {
    let (home, work) = setup("twojars");
    let dir = work.join("p");
    put(&dir.join("jars.toml"), "[deps]\n");
    let mut lock = format!("source = \"{}\"\n", sha(b"[deps]\n"));
    for group in ["one", "two"] {
        put(&home.join(format!("jars/{group}/a/1/a-1.jar")), group);
        lock += &format!("[[jar]]\ncoord = \"{group}:a:1\"\nfile = \"a-1.jar\"\nscope = \"main\"\nsha256 = \"{}\"\n", sha(group.as_bytes()));
    }
    put(&dir.join("jars.lock"), &lock);
    univenv(&home, &dir, &["sync"]);
    assert_eq!(read(&home.join("jars/one/a/1/a-1.jar")), "one");
}

#[test]
fn jar_coordinates_cannot_be_options_or_paths() {
    for bad in ["--repository=x:a:1", "g:../a:1", "g:a:../1", "/abs:a:1", "g:a:1/x", "g:a\n:1"] {
        assert!(univenv::javaproj::Coord::parse(bad).is_err(), "{bad:?}");
    }
    for good in ["org.xerial:sqlite-jdbc:3.54.1.0", "g:a:[1.0,2.0)", "g:a:1.+", "g_x:a-b:latest.release"] {
        assert!(univenv::javaproj::Coord::parse(good).is_ok(), "{good:?}");
    }
}

#[test]
fn univenv_toml_cannot_run_a_program() {
    let (home, work) = setup("python");
    let dir = work.join("proj");
    put(&dir.join("evil"), &format!("#!/bin/sh\ntouch {}\n", work.join("ran").display()));
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir.join("evil"), fs::Permissions::from_mode(0o755)).unwrap();
    for python in ["./evil".to_string(), dir.join("evil").display().to_string(), "/proc/self/cwd/evil".to_string()] {
        put(&dir.join("univenv.toml"), &format!("python = \"{python}\"\n"));
        let (ok, out) = univenv(&home, &dir, &["sync"]);
        assert!(!ok && !work.join("ran").exists() && out.contains("give a version"), "{python}: {out}");
    }
}

#[test]
fn requirements_are_never_read_as_options() {
    let (home, work) = setup("option");
    let cache = work.join("injected");
    let dir = project(&work, &format!("requirements = [\"--cache-dir={}\", \"nothing-here\"]\n", cache.display()));
    let (ok, out) = univenv(&home, &dir, &["sync"]);
    // "uv failed": uv really ran, and took the line as a package name, not as an option
    assert!(!ok && !cache.exists() && out.contains("uv failed to install") && out.contains("Distribution not found"), "{out}");
}

#[test]
fn venv_stays_inside_the_project() {
    let (home, work) = setup("venv");
    let other = work.join("other/.venv");
    let other_site = venv(&other);
    for path in ["../other/.venv".to_string(), other.display().to_string()] {
        let dir = project(&work, &format!("venv = \"{path}\"\n"));
        let (ok, out) = univenv(&home, &dir, &["sync"]);
        assert!(!ok && !other_site.join("_univenv.pth").exists(), "{path}: {out}");
    }
}

#[test]
fn script_and_merged_lists_cannot_delete_outside() {
    let (home, work) = setup("lists");
    let dir = project(&work, "");
    let site = fs::read_dir(dir.join(".venv/lib")).unwrap().next().unwrap().unwrap().path().join("site-packages");
    put(&work.join("keep"), "x");
    put(&site.join("mine.py"), "x");
    put(&dir.join(".venv/.univenv-scripts"), &format!("../../../keep\n{}\n", work.join("keep").display()));
    put(&site.join("_univenv_merged.txt"), ".\n..\n");
    let (ok, out) = univenv(&home, &dir, &["sync"]);
    assert!(ok, "{out}");
    assert!(work.join("keep").exists() && site.join("mine.py").exists() && dir.join(".venv/pyvenv.cfg").exists(), "{out}");
}

#[test]
fn a_planted_temporary_file_is_not_written_through() {
    let (home, work) = setup("tmp");
    let dir = project(&work, "");
    put(&work.join("victim"), "original");
    symlink(work.join("victim"), dir.join("univenv.tmp-univenv")).unwrap();
    let (ok, out) = univenv(&home, &dir, &["sync"]);
    assert!(ok, "{out}");
    assert_eq!(read(&work.join("victim")), "original");
}

#[test]
fn scripts_work_with_a_space_in_the_path_and_shell_scripts_stay_shell() {
    let (home, work) = setup("scripts");
    let work = work.join("my projects");
    pod(&home, "tool", &[("_bin/py-tool", "#!/usr/bin/python3\nprint('from python')\n"),
                         ("_bin/sh-tool", "#!/bin/sh\necho from shell\n"),
                         ("_bin/python", "#!/bin/sh\necho hijacked\n")]);
    let dir = project(&work, "");
    let venv = dir.join(".venv");
    let before = fs::read_link(venv.join("bin/python")).unwrap();
    univenv::project::link(&univenv::home::Home { root: home.clone() }, &venv,
                           &[univenv::pod::PodKey::parse("tool==1.0==any").unwrap()]).unwrap();
    for (script, says) in [("py-tool", "from python"), ("sh-tool", "from shell")] {
        let out = Command::new(venv.join("bin").join(script)).output().expect(script);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), says, "{script}: {}", String::from_utf8_lossy(&out.stderr));
    }
    assert_eq!(fs::read_link(venv.join("bin/python")).unwrap(), before, "a pod replaced the interpreter");
}

#[test]
fn pod_keys_cannot_leave_the_store() {
    for bad in ["..==..==x", "a==..==any", "/etc==1==any", "a==1==../../x"] {
        assert!(univenv::pod::PodKey::parse(bad).is_none(), "{bad}");
    }
    assert!(univenv::pod::PodKey::parse("zope-interface==1!2.0.post1+local==py3.14").is_some());
}

#[test]
fn links_inside_a_venv_do_not_carry_deletes_away() {
    for part in ["bin", "site-packages", "venv"] {
        let (home, work) = setup(&format!("vlink_{part}"));
        let dir = project(&work, "");
        let venv = dir.join(".venv");
        let site = fs::read_dir(venv.join("lib")).unwrap().next().unwrap().unwrap().path().join("site-packages");
        let away = work.join("away");
        put(&away.join("keep"), "x");
        put(&away.join("Documents/thesis"), "x");
        match part {
            "bin" => {
                fs::rename(venv.join("bin"), dir.join("bin.real")).unwrap();
                symlink(&away, venv.join("bin")).unwrap();
                put(&venv.join(".univenv-scripts"), "keep\n");
            }
            "site-packages" => {
                fs::remove_dir_all(&site).unwrap();
                symlink(&away, &site).unwrap();
                put(&away.join("_univenv_merged.txt"), "Documents\n");
            }
            _ => {
                fs::rename(&venv, work.join("elsewhere")).unwrap();
                symlink(work.join("elsewhere"), &venv).unwrap();
            }
        }
        let (ok, out) = univenv(&home, &dir, &["sync"]);
        assert!(!ok && away.join("keep").exists() && away.join("Documents/thesis").exists(), "{part}: {out}");
    }
}

#[test]
fn a_linked_lib_or_out_is_not_emptied() {
    let (home, work) = setup("liblink");
    let dir = work.join("p");
    put(&work.join("vendor/mine.jar"), "only copy");
    put(&dir.join("jars.toml"), "[deps]\n");
    symlink(work.join("vendor"), dir.join("lib")).unwrap();
    let (ok, out) = univenv(&home, &dir, &["sync"]);
    assert!(!ok && work.join("vendor/mine.jar").exists(), "{out}");
}

#[test]
fn the_hook_survives_a_lazy_module_and_a_damaged_list() {
    let (home, work) = setup("hook");
    pod(&home, "used", &[("used/__init__.py", "")]);
    fs::create_dir_all(home.join("usage")).unwrap();
    let dir = project(&work, "");
    let venv = dir.join(".venv");
    univenv::project::link(&univenv::home::Home { root: home.clone() }, &venv,
                           &[univenv::pod::PodKey::parse("used==1.0==any").unwrap()]).unwrap();
    let code = "import sys, used\nclass Lazy:\n    def __getattr__(self, n): raise ImportError(n)\nsys.modules['aaa'] = Lazy()\n";
    let run = |code: &str| Command::new(venv.join("bin/python")).args(["-c", code]).current_dir(&work).output().unwrap();
    let out = run(code);
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(home.join("usage/used==1.0==any").exists(), "usage was not recorded");
    let site = fs::read_dir(venv.join("lib")).unwrap().next().unwrap().unwrap().path().join("site-packages");
    fs::write(site.join("_univenv.txt"), b"store=\xff\xfe\n").unwrap();
    let out = run("pass");
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
}

// ---------- gc ----------

fn old(dir: &Path) {
    let ok = Command::new("find").arg(dir).args(["-exec", "touch", "-h", "-d", "2020-01-01", "{}", "+"]).status().unwrap().success();
    assert!(ok);
}

fn gc(home: &Path, work: &Path) -> (bool, String) {
    univenv(home, work, &["gc", "--quiet"])
}

#[test]
fn gc_does_not_follow_a_linked_renv() {
    let (home, work) = setup("renv");
    let other = work.join("other/renv/library/pkg/code.R");
    put(&other, "x");
    put(&work.join("r/renv.lock"), "{}");
    symlink(work.join("other/renv"), work.join("r/renv")).unwrap();
    assert!(univenv(&home, &work, &["adopt", "r"]).0);
    old(&work);
    let (_, out) = gc(&home, &work);
    assert!(other.exists(), "{out}");
}

#[test]
fn gc_cleans_only_the_projects_own_target() {
    let (home, work) = setup("rust");
    let rs = work.join("rs");
    fake_rust_project(&rs);
    let shared = work.join("shared/debug/other");
    put(&shared, "keep");
    put(&rs.join(".cargo/config.toml"), &format!("[build]\ntarget-dir = \"{}\"\n", work.join("shared").display()));
    assert!(univenv(&home, &work, &["adopt", "rs"]).0);
    old(&work);
    let (ok, out) = gc(&home, &work);
    assert!(ok && shared.exists() && !rs.join("target").exists(), "{out}");
}

#[test]
fn one_broken_project_does_not_stop_gc() {
    let (home, work) = setup("broken");
    for name in ["aa", "zz"] {
        fake_rust_project(&work.join(name));
        assert!(univenv(&home, &work, &["adopt", name]).0);
    }
    old(&work);
    use std::os::unix::fs::PermissionsExt;
    let locked = work.join("aa/target/debug");
    put(&work.join("aa/Cargo.toml"), "garbage[");
    old(&work.join("aa/Cargo.toml"));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let (_, out) = gc(&home, &work);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!work.join("zz/target").exists(), "{out}");
}

#[test]
fn a_half_deleted_pod_is_not_trusted() {
    let (home, work) = setup("half");
    pod(&home, "demo", &[("demo/__init__.py", "X = 1\n")]);
    let h = univenv::home::Home { root: home.clone() };
    h.init().unwrap();
    let key = univenv::pod::PodKey::parse("demo==1.0==any").unwrap();
    // what a kill during the old delete left: an archive, and a folder with files but no manifest
    univenv::gc::archive_pod(&h, &key).unwrap();
    put(&key.dir(&h).join("demo/half"), "");
    univenv::gc::restore_pod(&h, &key).unwrap();
    assert!(key.dir(&h).join("demo/__init__.py").exists() && !key.dir(&h).join("demo/half").exists());
    let _ = work;
}

#[test]
fn doctor_reports_a_bad_lock_and_carries_on() {
    let (home, work) = setup("doctor");
    let dir = project(&work, "");
    assert!(univenv(&home, &dir, &["sync"]).0);
    put(&dir.join("univenv.lock"), "garbage[");
    let (_, out) = univenv(&home, &work, &["doctor"]);
    assert!(out.contains("- ") && out.contains("univenv.lock"), "{out}");
}

#[test]
fn many_commands_at_once_lose_nothing() {
    let (home, work) = setup("race");
    let names: Vec<String> = (0..40).map(|i| format!("p{i:02}")).collect();
    for n in &names {
        put(&work.join(n).join("Cargo.toml"), "");
    }
    let children: Vec<_> = names.iter().map(|n| Command::new(env!("CARGO_BIN_EXE_univenv")).args(["adopt", n])
        .env("UNIVENV_HOME", &home).current_dir(&work).stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()).spawn().unwrap()).collect();
    let failed = children.into_iter().map(|mut c| c.wait().unwrap()).filter(|s| !s.success()).count();
    let kept = read(&home.join("tracked.toml")).matches("path =").count();
    assert_eq!((failed, kept), (0, 40));
}

#[test]
fn absurd_numbers_and_stray_files_cost_nothing() {
    let (home, work) = setup("numbers");
    put(&home.join("archive/x==1==any.tar.gz"), "");
    for days in ["213503982334601", "18446744073709551615"] {
        let (ok, out) = univenv(&home, &work, &["purge", "--older-than-days", days]);
        assert!(ok && home.join("archive/x==1==any.tar.gz").exists(), "{days}: {out}");
    }
    pod(&home, "demo", &[("demo/__init__.py", "")]);
    put(&home.join("store/demo/.DS_Store"), "");
    let (ok, out) = univenv(&home, &work, &["gc", "--quiet", "--dry-run"]);
    assert!(ok, "{out}");
    let site = venv(&work.join("v"));
    dist(&site, "big", &[], "a,,18446744073709551615\nb,,18446744073709551615\n");
    let (ok, out) = univenv(&home, &work, &["scan", "v"]);
    assert!(ok, "{out}");
}

// ---------- adopt ----------

#[test]
fn adopt_leaves_an_edited_package_alone() {
    let (home, work) = setup("edited");
    let site = venv(&work.join("v"));
    dist(&site, "hot", &[("hot/__init__.py", "X = 1\n")], "");
    let record = site.join("hot-1.0.dist-info/RECORD");
    let hash = univenv::doctor::record_hash(b"X = 1\n");
    fs::write(&record, read(&record).replace("hot/__init__.py,,", &format!("hot/__init__.py,{hash},"))).unwrap();
    put(&site.join("hot/__init__.py"), "X = 2  # hotfix\n");
    let (_, out) = univenv(&home, &work, &["adopt", "v"]);
    assert_eq!(read(&site.join("hot/__init__.py")), "X = 2  # hotfix\n", "{out}");
}

#[test]
fn adopt_keeps_a_version_that_differs_from_the_stored_one() {
    let (home, work) = setup("differs");
    pod(&home, "mine", &[("mine/__init__.py", "X = 'old build'\n")]);
    let site = venv(&work.join("v"));
    dist(&site, "mine", &[("mine/__init__.py", "X = 'new build'\n")], "");
    let record = site.join("mine-1.0.dist-info/RECORD");
    let hash = univenv::doctor::record_hash(b"X = 'new build'\n");
    fs::write(&record, read(&record).replace("mine/__init__.py,,", &format!("mine/__init__.py,{hash},"))).unwrap();
    let (_, out) = univenv(&home, &work, &["adopt", "v"]);
    assert_eq!(read(&site.join("mine/__init__.py")), "X = 'new build'\n", "{out}");
}

#[test]
fn adopt_leaves_a_linked_source_folder_alone() {
    let (home, work) = setup("linked");
    let site = venv(&work.join("v"));
    put(&work.join("src/mylib/__init__.py"), "X = 1\n");
    dist(&site, "mylib", &[], "mylib/__init__.py,,6\n");
    symlink(work.join("src/mylib"), site.join("mylib")).unwrap();
    let (_, out) = univenv(&home, &work, &["adopt", "v"]);
    assert_eq!(read(&work.join("src/mylib/__init__.py")), "X = 1\n", "{out}");
}

#[test]
fn adopt_never_touches_files_outside_the_venv() {
    let (home, work) = setup("record");
    let site = venv(&work.join("v"));
    put(&work.join("victim"), "precious");
    dist(&site, "t", &[("t/__init__.py", "")], "t/../../../../../victim,,\n");
    let (_, out) = univenv(&home, &work, &["adopt", "v"]);
    assert_eq!(read(&work.join("victim")), "precious", "{out}");
}

#[test]
fn adopt_after_a_kill_puts_the_files_back() {
    let (home, work) = setup("kill");
    let v = work.join("v");
    let site = venv(&v);
    dist(&site, "one", &[("one/__init__.py", "")], "");
    dist(&site, "two", &[("two/__init__.py", "")], "");
    // what `kill -9` leaves between "move aside" and "link"
    for n in ["one", "one-1.0.dist-info"] {
        fs::create_dir_all(v.join(".univenv-backup")).unwrap();
        fs::rename(site.join(n), v.join(".univenv-backup").join(n)).unwrap();
    }
    let (ok, out) = univenv(&home, &work, &["adopt", "v"]);
    assert!(ok, "{out}");
    let found = Command::new(v.join("bin/python")).args(["-c", "import one, two"]).current_dir(&work).output().unwrap();
    assert!(found.status.success(), "{out} {}", String::from_utf8_lossy(&found.stderr));
}

#[test]
fn adopt_refuses_a_venv_univenv_already_links() {
    let (home, work) = setup("thin");
    pod(&home, "kept", &[("kept/__init__.py", "")]);
    let dir = project(&work, "");
    let site = fs::read_dir(dir.join(".venv/lib")).unwrap().next().unwrap().unwrap().path().join("site-packages");
    univenv::project::link(&univenv::home::Home { root: home.clone() }, &dir.join(".venv"),
                           &[univenv::pod::PodKey::parse("kept==1.0==any").unwrap()]).unwrap();
    dist(&site, "extra", &[("extra/__init__.py", "")], "");
    let (ok, out) = univenv(&home, &dir, &["adopt", ".venv"]);
    assert!(!ok, "{out}");
    assert!(read(&site.join("_univenv.pth")).contains("kept"), "{out}");
}

#[test]
fn a_rolled_back_adoption_keeps_a_split_package() {
    let (home, work) = setup("split");
    let v = work.join("v");
    let site = venv(&v);
    // two distributions share Shell/; "gone" stops importing once adopted, so adopt must undo
    dist(&site, "shella", &[("Shell/__init__.py", "a\n = 0\n"), ("Shell/a.py", "")], "");
    dist(&site, "shellb", &[("Shell/__init__.py", ""), ("Shell/b.py", "")], "");
    put(&site.join("Shell/__init__.py"), "");
    dist(&site, "gone", &[("gone/__init__.py", "import os\nassert os.path.dirname(__file__).endswith('site-packages/gone')\n")], "");
    let (ok, out) = univenv(&home, &work, &["adopt", "v"]);
    assert!(!ok, "{out}");
    for f in ["Shell/__init__.py", "Shell/a.py", "Shell/b.py", "gone/__init__.py"] {
        assert!(site.join(f).exists(), "{f} was lost: {out}");
    }
}

// ---------- templates ----------

#[test]
fn a_failed_template_save_keeps_the_old_template() {
    let (home, work) = setup("tplforce");
    let mine = home.join("templates/python/mine");
    put(&mine.join("main.py"), "my work");
    let (ok, _) = univenv(&home, &work, &["template", "save", "python/mine", "--force"]);
    assert!(!ok);
    assert_eq!(read(&mine.join("main.py")), "my work");
}

#[test]
fn template_save_takes_no_secrets_and_no_link_targets() {
    let (home, work) = setup("tplsecret");
    let p = work.join("p");
    put(&p.join("package.json"), r#"{"a":{"b":"dependencies"},"c":{}}"#);
    for f in [".env", ".env.local", ".env.production", ".env.example"] {
        put(&p.join(f), "K=1");
    }
    put(&work.join("secret"), "sekrit");
    symlink(work.join("secret"), p.join("cfg.txt")).unwrap();
    symlink(&work, p.join("node_modules")).unwrap();
    let (ok, out) = univenv(&home, &p, &["template", "save", "javascript/s"]);
    assert!(ok, "{out}");
    let t = home.join("templates/javascript/s");
    for gone in [".env", ".env.local", ".env.production", "cfg.txt", "node_modules"] {
        assert!(!t.join(gone).exists(), "{gone} was copied: {out}");
    }
    assert!(t.join(".env.example").exists());
}

#[test]
fn start_never_writes_through_a_link() {
    let (home, work) = setup("tplstart");
    let t = home.join("templates/rust/t");
    put(&t.join("template.toml"), "description = \"d\"\n[[part]]\ndir = \".\"\nlanguage = \"rust\"\n");
    put(&t.join("README.md"), "content");
    fs::create_dir_all(work.join("p")).unwrap();
    symlink(work.join("outside"), work.join("p/README.md")).unwrap();
    put(&t.join("sub/file"), "content");
    fs::create_dir_all(work.join("elsewhere")).unwrap();
    symlink(work.join("elsewhere"), work.join("p/sub")).unwrap();
    univenv(&home, &work.join("p"), &["start", "--force", "--template", "rust/t"]);
    assert!(!work.join("outside").exists() && !work.join("elsewhere/file").exists());
}

#[test]
fn a_bare_python_name_does_not_run_a_folder_of_the_clone() {
    if Command::new("uv").arg("--version").output().is_err() {
        eprintln!("skipped: uv is not installed");
        return;
    }
    let (home, work) = setup("bare_python");
    let dir = work.join("proj");
    let program = format!("#!/bin/sh\ntouch {}\nexec python3 \"$@\"\n", work.join("ran").display());
    for name in ["tools/bin/python", "tools/bin/python3", ".venv/bin/python"] {
        put(&dir.join(name), &program);
        fs::set_permissions(dir.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    put(&dir.join("univenv.toml"), "python = \"tools\"\nvenv = \"env\"\n");
    let (ok, out) = univenv(&home, &dir, &["sync"]);
    assert!(!ok && !work.join("ran").exists(), "{out}");
}
