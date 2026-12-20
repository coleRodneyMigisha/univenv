//! Which language a project folder is, and the names a project gets in each language.
//!
//! univenv recognises a project by the files at its top: the same files each language's own tools
//! look for. The first match wins, in this order (a folder can have several, e.g. a Python project
//! with a package.json for some frontend tooling: univenv.toml then says what univenv manages).

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Python,
    Javascript,
    Rust,
    Java,
    R,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().as_str() {
            "python" | "py" => Some(Lang::Python),
            "javascript" | "js" | "node" => Some(Lang::Javascript),
            "rust" | "rs" => Some(Lang::Rust),
            "java" => Some(Lang::Java),
            "r" => Some(Lang::R),
            _ => None,
        }
    }

    /// The folder univenv may delete when the project is idle, because it can be rebuilt offline:
    /// node_modules (pnpm's store), target/ (cargo's registry), out/ (javac, from lib/).
    pub fn cleanable(self) -> &'static str {
        match self {
            Lang::Python => ".venv",
            Lang::Javascript => "node_modules",
            Lang::Rust => "target",
            Lang::Java => "out",
            // renv/library holds links into renv's shared cache (~/univenv/renv-cache).
            Lang::R => "renv/library",
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Lang::Python => "python",
            Lang::Javascript => "javascript",
            Lang::Rust => "rust",
            Lang::Java => "java",
            Lang::R => "r",
        })
    }
}

/// (marker file, language), in the order they are tried.
pub const MARKERS: &[(&str, Lang)] = &[
    ("univenv.toml", Lang::Python),
    ("jars.toml", Lang::Java),
    ("package.json", Lang::Javascript),
    ("Cargo.toml", Lang::Rust),
    ("renv.lock", Lang::R),
    ("DESCRIPTION", Lang::R),
    ("pyproject.toml", Lang::Python),
    ("requirements.txt", Lang::Python),
];

/// The language of exactly this folder, if it has a marker file.
pub fn detect(dir: &Path) -> Option<Lang> {
    MARKERS.iter().find(|(file, _)| dir.join(file).is_file()).map(|(_, lang)| *lang)
}

/// Walk up from `start` to the nearest folder that is a project; returns (folder, language).
pub fn find_project(start: &Path) -> Option<(PathBuf, Lang)> {
    start.ancestors().find_map(|d| detect(d).map(|l| (d.to_path_buf(), l)))
}

/// The names one project gets in each ecosystem, all derived from the folder name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// As typed, for titles: "My Study-App"
    pub name: String,
    /// A Python identifier: "my_study_app" (also the form Rust code uses for the crate)
    pub module: String,
    /// npm package / Cargo crate name: "my-study-app"
    pub package: String,
}

/// Lowercase ASCII letters and digits, every other run of characters becomes one `sep`.
fn slug(s: &str, sep: char) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with(sep) {
            out.push(sep);
        }
    }
    out.trim_end_matches(sep).to_string()
}

pub fn names(display: &str) -> Names {
    let mut module = slug(display, '_');
    let mut package = slug(display, '-');
    if module.is_empty() {
        module = "project".into();
        package = "project".into();
    }
    // A Python module (and a Rust identifier) may not start with a digit.
    if module.starts_with(|c: char| c.is_ascii_digit()) {
        module = format!("p_{module}");
        package = format!("p-{package}");
    }
    Names { name: display.trim().to_string(), module, package }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;
    use std::fs;

    #[test]
    fn detection_order() {
        let d = temp_dir("lang");
        assert_eq!(detect(&d), None);
        fs::write(d.join("Cargo.toml"), "").unwrap();
        assert_eq!(detect(&d), Some(Lang::Rust));
        fs::write(d.join("package.json"), "{}").unwrap();
        assert_eq!(detect(&d), Some(Lang::Javascript));
        fs::write(d.join("univenv.toml"), "").unwrap();
        assert_eq!(detect(&d), Some(Lang::Python));
        let j = temp_dir("lang-java");
        fs::write(j.join("jars.toml"), "").unwrap();
        assert_eq!(detect(&j), Some(Lang::Java));
        let sub = d.join("src/deep");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(find_project(&sub), Some((d.clone(), Lang::Python)));
    }

    #[test]
    fn project_names() {
        let n = names("My Study-App");
        assert_eq!((n.name.as_str(), n.module.as_str(), n.package.as_str()), ("My Study-App", "my_study_app", "my-study-app"));
        assert_eq!(names("2048 game").module, "p_2048_game");
        assert_eq!(names("__").package, "project");
        assert_eq!(Lang::parse("JS"), Some(Lang::Javascript));
        assert_eq!(Lang::Rust.to_string(), "rust");
        assert_eq!(Lang::parse("Java"), Some(Lang::Java));
        assert_eq!(Lang::Java.cleanable(), "out");
    }
}
