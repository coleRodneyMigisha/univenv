// Day 2 check: the home folder, pods, deduplication, usage markers.
mod common;
use common::*;
use univenv::distinfo::scan_site;
use univenv::home::Home;
use univenv::pod::{self, PodKey};

#[test]
fn day2_home_and_registry() {
    let home = Home { root: temp_dir("d2_home") };
    home.init().unwrap();
    for d in ["store", "archive", "usage"] {
        assert!(home.root.join(d).is_dir(), "{d} missing");
    }
    home.register(std::path::Path::new("/x/b"), true).unwrap();
    home.register(std::path::Path::new("/x/a"), true).unwrap();
    home.register(std::path::Path::new("/x/a"), true).unwrap();
    assert_eq!(home.projects().unwrap().len(), 2);
}

#[test]
fn day2_pods_are_shared() {
    let home = Home { root: temp_dir("d2_pods") };
    home.init().unwrap();
    let (site1, site2) = (temp_dir("d2_site1"), temp_dir("d2_site2"));
    fake_dist(&site1, "shared", "1.0", "py3-none-any", &[("shared/__init__.py", "A=1\n")]);
    fake_dist(&site2, "shared", "1.0", "py3-none-any", &[("shared/__init__.py", "A=1\n")]);
    let d1 = scan_site(&site1).unwrap().0;
    let d2 = scan_site(&site2).unwrap().0;
    let (k1, created1) = pod::import_dist(&home, &site1, &d1[0], "3.14").unwrap();
    let (k2, created2) = pod::import_dist(&home, &site2, &d2[0], "3.11").unwrap();
    assert!(created1 && !created2, "the second copy must reuse the pod");
    assert_eq!(k1, k2);
    assert_eq!(k1.to_string(), "shared==1.0==any");
    assert!(k1.dir(&home).join("shared/__init__.py").exists());
    assert_eq!(pod::list(&home).unwrap().len(), 1);
    assert_eq!(PodKey::parse("shared==1.0==any"), Some(k1.clone()));
    pod::touch(&home, &k1).unwrap();
    assert!(k1.marker(&home).exists());
    let (ok, out) = univenv(&home.root, &home.root, &["ls", "--pods"]);
    assert!(ok && out.contains("shared==1.0==any"), "{out}");
}
