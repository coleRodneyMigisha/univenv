//! reading what is installed: every installed package ("distribution") has a `NAME-VERSION.dist-info` folder in site-packages with three files that matter to us:
//!     METADATA    - "Name: requests" / "Version: 2.34.2" (email-style headers)
//!     WHEEL       - "Tag: py3-none-any" (what Python/platform it was built for)
//!     RECORD      - a CSV list of EVERY file the package installed: path, hash, size
//! RECORD is the key: it tells us exactly which files belong to which package


use crate::names;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};


/// one line of RECORD
#[derive(Debug, Clone, PartialEq)]
pub struct RecordEntry {
    /// Path relative to site-packages, with "/" separators (may start with "../" for scripts).
    pub path: String,
    /// "sha256=<based>" or None (RECORD itself, and .pyc files, have no hash)
    pub hash: Option<String>,
    pub size: Option<u64>
}

/// one installed package
#[derive(Debug, Clone)]
pub struct Dist {
    pub dist_info: PathBuf,
    /// normalised name (see names::normalize)
    pub name: String,
    pub version: String,
    pub tags: Vec<String>,
    pub record: Vec<RecordEntry>,
    // installed with `pip install -e` (points at a source folder): univenv leaves these alone
    pub editable: bool,
}

impl Dist {
    /// bytes on disk according to RECORD
    pub fn size(&self) -> u64 {
        self.record.iter().filter_map(|e| e.size).fold(0, u64::saturating_add)
    }

    /// the import names this package provides, e.g. ["requests"] or ["_pytest", "py", "pytest"]
    /// uses top_level.txt when present, otherwise works them out from RECORD
    pub fn top_level_modules(&self) -> Vec<String> {
        if let Ok(text) = fs::read_to_string(self.dist_info.join("top_level.txt")) {
            let mut v: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains('/')).map(String::from).collect();
            v.sort();
            v.dedup();
            if !v.is_empty() {
                return v;
            }
        }
        let mut v = Vec::new();
        for e in &self.record {
            if e.path.starts_with("..") {
                continue;
            }
            let first = e.path.split('/').next().unwrap_or("");
            let is_dir = e.path.contains('/');
            let name = if is_dir {
                if first.ends_with(".dist-info") || first.ends_with(".data") || first == "__pycache__" || first == "bin" || !e.path.ends_with("/__init__.py") || e.path.matches('/').count() != 1 {
                    continue;
                }
                first.to_string()
            } else if let Some(stem) = first.strip_suffix(".py") {
                stem.to_string()
            } else if first.ends_with(".so") {
                first.split('.').next().unwrap_or("").to_string()
            } else {
                continue;
            };
            if !name.is_empty() {
                v.push(name);
            }
        }
        v.sort();
        v.dedup();
        v
    }
}


/// if a RECORD path is a console script, return its file name
/// normal venv installs write "../../../bin/NAME"; `--target` installs write "bin/NAME"
pub fn script_name(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("../../../bin/").or_else(|| path.strip_prefix("bin/"))?;
    (names::plain_name(rest) && !is_venv_own(rest)).then_some(rest)
}

/// the names a venv itself needs in bin/: no package's script may replace them
pub fn is_venv_own(name: &str) -> bool {
    name.starts_with("activate") || name.strip_prefix("python").is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 't' | 'w' | 'd')))
}

/// false if a RECORD path climbs out on the way, like "pkg/../../x". (Paths that start with ".." or "/" are data files outside site-packages, which every user of RECORD leaves alone.)
fn stays_inside(path: &str) -> bool {
    path.starts_with("..") || path.starts_with('/') || Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
}

/// email-style headers ("Key: value" lines) up to the first blank line
pub fn parse_headers(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            break; // the long description starts after the first blank line
        }
        if let Some((k, v)) = line.split_once(':') && !k.starts_with(' ') && !k.starts_with('\t') {
            out.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}


/// split one CSV line into fields
/// RECORD uses standard CSV: a feild containing a comma is wrapped in double quotes, and a quote inside such a field is doubled ("")
pub fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, in_quotes) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => in_quotes = !in_quotes, (',', false) => fields.push(std::mem::take(&mut cur)), _ => cur.push(c)
        }
    }
    fields.push(cur);
    fields
}

/// one RECORD line -> RecordEntry (None for a blank or malformed line)
pub fn parse_record_line(line: &str) -> Option<RecordEntry> {
    if line.trim().is_empty() {
        return None;
    }
    let f = split_csv_line(line);
    if f.len() != 3 || f[0].is_empty() {
        return None;
    }
    Some(RecordEntry {
        path: f[0].clone(),
        hash: (!f[1].is_empty()).then(|| f[1].clone()),
        size: f[2].parse().ok()
    })
}


/// read one *.dist-info folder
pub fn read_dist(dist_info: &Path) -> Result<Dist> {
    let meta = fs::read_to_string(dist_info.join("METADATA")).with_context(|| format!("no METADATA in {}", dist_info.display()))?;
    let headers = parse_headers(&meta);
    let get = |key: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone());
    let (Some(name), Some(version)) = (get("Name"), get("Version")) else {
        bail!("METADATA in {} has no Name or Version", dist_info.display());
    };
    let wheel = fs::read_to_string(dist_info.join("WHEEL")).unwrap_or_default();
    let tags = parse_headers(&wheel).into_iter().filter(|(k, _)| k == "Tag").map(|(_, v)| v).collect();
    let record_text = fs::read_to_string(dist_info.join("RECORD")).with_context(|| format!("no RECORD in {} cannot tell which files belong to it)", dist_info.display()))?;
    let record: Vec<RecordEntry> = record_text.lines().filter_map(parse_record_line).collect();
    if let Some(e) = record.iter().find(|e| !stays_inside(&e.path)) {
        bail!("RECORD in {} has an unsafe path: {:?}", dist_info.display(), e.path);
    }
    let direct_url = fs::read_to_string(dist_info.join("direct_url.json")).unwrap_or_default();
    let editable = direct_url.replace(' ', "").contains("\"editable\":true");
    Ok(Dist { dist_info: dist_info.to_path_buf(), name: names::normalize(&name), version, tags, record, editable })
}

/// every package installed in a site-packages folder, sorted by name
/// unreadable dist-info folders are reported in the second list instead of stopping the scan
pub fn scan_site(site: &Path) -> Result<(Vec<Dist>, Vec<String>)> {
    let mut dists = Vec::new();
    let mut problems = Vec::new();
    for entry in fs::read_dir(site).with_context(|| format!("cannot list {}", site.display()))? {
        let path = entry?.path();
        if path.is_dir() && path.extension().is_some_and(|e| e == "dist-info") {
            match read_dist(&path) {
                Ok(d) => dists.push(d),
                Err(e) => problems.push(format!("{e:#}"))
            }
        }
    }
    dists.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));
    Ok((dists, problems))
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{fake_dist, temp_dir};

    #[test]
    fn csv_with_quotes() {
        assert_eq!(split_csv_line("a,b,c"), vec!["a", "b", "c"]);
        assert_eq!(split_csv_line("\"x,y\",sha256=Q,12"), vec!["x,y", "sha256=Q", "12"]);
        assert_eq!(split_csv_line("\"say \"\"hi\"\"\",,"), vec!["say \"hi\"", "", ""]);
    }

    #[test]
    fn record_lines() {
        let e = parse_record_line("requests/api.py,sha256=abc,6449").unwrap();
        assert_eq!((e.path.as_str(), e.hash.as_deref(), e.size), ("requests/api.py", Some("sha256=abc"), Some(6449)));
        let r = parse_record_line("requests-2.34.2.dist-info/RECORD,,").unwrap();
        assert_eq!((r.hash, r.size), (None, None));
        assert!(parse_record_line("").is_none());
    }

    #[test]
    fn scripts_are_recognized() {
        assert_eq!(script_name("../../../bin/coverage"), Some("coverage"));
        assert_eq!(script_name("bin/pygmentize"), Some("pygmentize"));
        assert_eq!(script_name("coverage/cmdline.py"), None);
        assert_eq!(script_name("../../../share/man/x.1"), None);
    }

    #[test]
    fn reads_a_fake_site() {
        let site = temp_dir("distinfo_site");
        fake_dist(&site, "Demo_Pkg", "1.2", "py3-none-any", &[("demo_pkg/__init__.py", "x = 1\n")], &[]);
        let (dists, problems) = scan_site(&site).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(dists.len(), 1);
        let d = &dists[0];
        assert_eq!((d.name.as_str(), d.version.as_str()), ("demo-pkg", "1.2"));
        assert_eq!(d.tags, vec!["py3-none-any"]);
        assert_eq!(d.top_level_modules(), vec!["demo_pkg"]);
        assert!(!d.editable);
        assert!(d.size() > 0);
    }
}