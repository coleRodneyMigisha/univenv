// Day 1 check: names, reading dist-info folders, `univenv scan`.
mod common;
use common::*;
use univenv::{distinfo, names};

#[test]
fn day1_names() {
    assert_eq!(names::normalize("Charset_Normalizer"), "charset-normalizer");
    assert_eq!(names::normalize("zope.interface"), "zope-interface");
    assert_eq!(names::pod_tag(&["py3-none-any".into()], "3.14"), "any");
    assert_eq!(names::pod_tag(&["cp314-cp314-manylinux_2_17_x86_64".into()], "3.14"), "py3.14");
    assert_eq!(names::requirement_name("Rich[jupyter]>=13"), "rich");
}

#[test]
fn day1_record_parsing() {
    assert_eq!(distinfo::split_csv_line("\"a,b\",sha256=x,3"), vec!["a,b", "sha256=x", "3"]);
    let e = distinfo::parse_record_line("pkg/mod.py,sha256=abc,12").unwrap();
    assert_eq!((e.path.as_str(), e.size), ("pkg/mod.py", Some(12)));
    assert_eq!(distinfo::script_name("../../../bin/tool"), Some("tool"));
    assert_eq!(distinfo::script_name("bin/tool"), Some("tool"));
    assert_eq!(distinfo::script_name("pkg/bin/x.py"), None);
}

#[test]
fn day1_scan_a_site() {
    let site = temp_dir("d1_site");
    fake_dist(&site, "Demo_Pkg", "1.5", "py3-none-any", &[("demo_pkg/__init__.py", "x=1\n")]);
    fake_dist(&site, "fastthing", "0.3", "cp314-cp314-linux_x86_64", &[("fastthing.py", "y=2\n")]);
    let (dists, problems) = distinfo::scan_site(&site).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(dists.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), vec!["demo-pkg", "fastthing"]);
    assert_eq!(dists[0].top_level_modules(), vec!["demo_pkg"]);
    assert_eq!(dists[1].top_level_modules(), vec!["fastthing"]);
    let (ok, out) = univenv(&temp_dir("d1_home"), &site, &["scan", "."]);
    assert!(ok, "{out}");
    assert!(out.contains("demo-pkg") && out.contains("1.5") && out.contains("2 packages"), "{out}");
}
