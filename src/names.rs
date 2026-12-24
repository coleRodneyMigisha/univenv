//! package names and pod tags
//! 
//! python package names are written many ways (`Charset_Normalizer`, `charset_normalizer`, `charset.normalizer` are all the same package)
//! PEP 503 defines once normal form: lower case, and every run of `_`, `-`, or `.` becomes a single `-`
//! univenv uses that form everywhere


/// "Charset_Normalizer" -> "charset-normalizer"
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_was_sep = false;
    for c in name.trim().chars() {
        if c == '-' || c == '_' || c == '.' {
            if !last_was_sep {
                out.push('-');
            }
            last_was_sep = true;
        } else {
            out.extend(c.to_lowercase());
            last_was_sep = false;
        }
    }
    out
}

/// one file or folder name and nothing else: joining it to a folder can never leave that folder
pub fn plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(|c: char| c == '/' || c == '\\' || c.is_control())
}

/// which pods can share a package? 
/// a wheels's tags (from its WHEEL file) say what it runs on
/// if EVERY tag ends in "-none-any", the package is pure Python and works on any Python 3, so its pod tag is "any"
/// anything else contains compiled code built for one Python version, so the pod tag is that version, e.g. "py3.14"
pub fn pod_tag(wheel_tags: &[String], python: &str) -> String {
    if !wheel_tags.is_empty() && wheel_tags.iter().all(|t| t.ends_with("-none-any")) {
        "any".to_string()
    } else {
        format!("py{python}")
    }
}

/// the name part of a requirement like "request>=2.30" or "rich[jupyter]==13.0", normalised
pub fn requirement_name(spec: &str) -> String {
    let end = spec.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')).unwrap_or(spec.len());
    normalize(&spec[..end])
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_like_pep_503() {
        assert_eq!(normalize("Charset_Normalizer"), "charset-normalizer");
        assert_eq!(normalize("zope.interface"), "zope-interface");
        assert_eq!(normalize("a__b--c"), "a-b-c");
        assert_eq!(normalize("Requests"), "requests");
    }

    #[test]
    fn pure_wheels_share_across_pythons() {
        let pure = vec!["py3-none-any".to_string()];
        let both = vec!["py2-none-any".to_string(), "py3-none-any".to_string()];
        let compiled = vec!["cp314-cp314-manylinux_2_17_x86_64".to_string()];
        assert_eq!(pod_tag(&pure, "3.14"), "any");
        assert_eq!(pod_tag(&both, "3.11"), "any");
        assert_eq!(pod_tag(&compiled, "3.14"), "py3.14");
        assert_eq!(pod_tag(&[], "3.14"), "py3.14"); // unknown: be safe, do not share
    }

    #[test]
    fn requirement_names() {
        assert_eq!(requirement_name("requests>=2.30"), "requests");
        assert_eq!(requirement_name("Rich[jupyter]==13.0"), "rich");
        assert_eq!(requirement_name("python_dateutil"), "python-dateutil");
    }
}