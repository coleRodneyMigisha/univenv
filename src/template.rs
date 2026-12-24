//! Project templates: folders of files with {{placeholders}}, in ~/univenv/templates/<lang>/<kind>/.
//!
//! A template is plain files you can edit at any time, plus a template.toml saying what it is and
//! what univenv must set up after copying (one [[part]] per language environment). `univenv start`
//! copies one into a new project; `univenv template save` makes one from a project you like.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use crate::home::Home;
use crate::lang::{Lang, Names};

pub const TEMPLATE_FILE: &str = "template.toml";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Sub-folder of the project this part lives in ("." = the project itself).
    pub dir: String,
    pub language: Lang,
    #[serde(default)]
    pub packages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateFile {
    pub description: String,
    #[serde(default)]
    pub next_steps: String,
    #[serde(rename = "part")]
    pub parts: Vec<Part>,
}

/// One template on disk, e.g. id "python/ml-train".
#[derive(Debug, Clone)]
pub struct Template {
    pub id: String,
    pub dir: PathBuf,
    pub file: TemplateFile,
}

pub fn root(home: &Home) -> PathBuf {
    home.root.join("templates")
}

pub fn load(dir: &Path, id: &str) -> Result<Template> {
    let p = dir.join(TEMPLATE_FILE);
    let file: TemplateFile = toml::from_str(&fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?)
        .with_context(|| format!("bad {}", p.display()))?;
    if file.parts.is_empty() {
        bail!("{}: needs at least one [[part]]", p.display());
    }
    Ok(Template { id: id.to_string(), dir: dir.to_path_buf(), file })
}

/// Every template under templates/<group>/<kind>/, sorted by id. Broken ones are reported, not hidden.
pub fn list(home: &Home) -> Result<(Vec<Template>, Vec<String>)> {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    let Ok(groups) = fs::read_dir(root(home)) else { return Ok((ok, bad)) };
    for g in groups.flatten().filter(|e| e.path().is_dir()) {
        for k in fs::read_dir(g.path())?.flatten().filter(|e| e.path().join(TEMPLATE_FILE).is_file()) {
            let id = format!("{}/{}", g.file_name().to_string_lossy(), k.file_name().to_string_lossy());
            match load(&k.path(), &id) {
                Ok(t) => ok.push(t),
                Err(e) => bad.push(format!("{id}: {e:#}")),
            }
        }
    }
    ok.sort_by(|a, b| a.id.cmp(&b.id));
    Ok((ok, bad))
}

/// The values placeholders are replaced with.
pub struct Vars {
    pub names: Names,
    pub year: String,
    pub author: String,
}

pub fn render(text: &str, v: &Vars) -> String {
    text.replace("{{name}}", &v.names.name)
        .replace("{{module}}", &v.names.module)
        .replace("{{package}}", &v.names.package)
        .replace("{{year}}", &v.year)
        .replace("{{author}}", &v.author)
}

/// Copy template `t` into `dest`, rendering placeholders in file names and in text files.
/// Never overwrites: files that already exist are left alone and returned as `skipped`.
pub fn instantiate(t: &Template, dest: &Path, v: &Vars) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let (mut written, mut skipped) = (Vec::new(), Vec::new());
    for e in WalkDir::new(&t.dir).min_depth(1).sort_by_file_name() {
        let e = e?;
        let rel = e.path().strip_prefix(&t.dir)?;
        if rel == Path::new(TEMPLATE_FILE) {
            continue;
        }
        let out = dest.join(render(&rel.to_string_lossy(), v));
        // a folder in `dest` that is a link elsewhere: nothing is written through it
        let leaves = out.parent().and_then(|p| p.canonicalize().ok()).zip(dest.canonicalize().ok()).is_none_or(|(p, d)| !p.starts_with(d));
        if leaves {
            skipped.push(out);
            continue;
        }
        if e.file_type().is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if out.symlink_metadata().is_ok() {
            skipped.push(out);
            continue;
        }
        let bytes = fs::read(e.path())?;
        match String::from_utf8(bytes) {
            Ok(text) => fs::write(&out, render(&text, v))?,
            Err(raw) => fs::write(&out, raw.into_bytes())?, // binary (an image...): copied as it is
        }
        if let Ok(meta) = fs::metadata(e.path()) {
            fs::set_permissions(&out, meta.permissions())?; // keeps scripts executable
        }
        written.push(out);
    }
    Ok((written, skipped))
}

// ---- making a template from a project ----------------------------------------------------------

/// Never copied into a template: other people's code, build output, history, secrets, lockfiles
/// (a new project should resolve fresh versions), and univenv's own per-project files.
const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", ".venv", "venv", "__pycache__", ".pytest_cache", ".ruff_cache",
    ".mypy_cache", "dist", "build", ".next", "out", ".idea", ".vscode", ".ipynb_checkpoints",
];
const SKIP_FILES: &[&str] = &[
    "univenv.toml", "univenv.lock", "pnpm-lock.yaml", "package-lock.json", "yarn.lock", "Cargo.lock",
    "uv.lock", "jars.lock", ".DS_Store",
];
/// Data and model files: what a project produces or downloads, not what a new project starts with.
const DATA_EXT: &[&str] = &[
    "csv", "tsv", "parquet", "feather", "xlsx", "json.gz", "pt", "pth", "ckpt", "keras", "h5", "onnx", "pkl",
    "joblib", "npy", "npz", "db", "sqlite", "sqlite3", "duckdb", "zip", "tar", "gz", "mp4", "tiff", "log",
];
const MAX_FILE: u64 = 1_000_000;

#[derive(Debug, Default)]
pub struct SaveReport {
    pub kept: Vec<PathBuf>,
    pub left_out: Vec<(PathBuf, &'static str)>,
    pub replaced: Vec<(PathBuf, usize)>,
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Replace `word` with `with` where it stands as a whole word (not inside a longer name).
/// Returns the new text and how many were replaced.
pub fn replace_word(text: &str, word: &str, with: &str) -> (String, usize) {
    if word.is_empty() {
        return (text.to_string(), 0);
    }
    let (mut out, mut n, mut rest) = (String::new(), 0, text);
    while let Some(i) = rest.find(word) {
        // The character just before the match: in `rest`, or (at its very start) the end of `out`.
        let before = if i > 0 { rest[..i].chars().last() } else { out.chars().last() };
        let after = rest[i + word.len()..].chars().next();
        out.push_str(&rest[..i]);
        if before.is_some_and(is_word_char) || after.is_some_and(is_word_char) {
            out.push_str(word);
        } else {
            out.push_str(with);
            n += 1;
        }
        rest = &rest[i + word.len()..];
    }
    out.push_str(rest);
    (out, n)
}

/// The project's names become placeholders. The code forms go first, so a folder called
/// "study_site" (where name and module are the same) becomes {{module}} in code, which is what
/// code needs. Names shorter than 4 characters are left alone: "app" or "api" is far more likely
/// to be ordinary code than the project's name.
fn placeholderise(text: &str, names: &Names) -> (String, usize) {
    let mut total = 0;
    let mut t = text.to_string();
    for (word, ph) in [(&names.module, "{{module}}"), (&names.package, "{{package}}"), (&names.name, "{{name}}")] {
        if word.chars().count() >= 4 {
            let (nt, n) = replace_word(&t, word, ph);
            t = nt;
            total += n;
        }
    }
    (t, total)
}

fn left_out_reason(path: &Path, size: u64) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_string();
    // .env, .env.local, .env.production ...: only the examples are safe to copy
    if (name == ".env" || name.starts_with(".env.")) && ![".example", ".sample", ".template"].iter().any(|e| name.ends_with(e)) {
        return Some("secrets (.env.example is kept)");
    }
    if SKIP_FILES.contains(&name.as_str()) {
        return Some("lockfile or univenv file");
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".jar") {
        return Some("library jar (jars.toml brings it back)");
    }
    if DATA_EXT.iter().any(|ext| lower.ends_with(&format!(".{ext}"))) {
        return Some("data or model file");
    }
    if size > MAX_FILE {
        return Some("larger than 1 MB");
    }
    None
}

/// The [[part]] list for a project: itself, or its sub-folders that are projects (backend/, frontend/).
pub fn guess_parts(src: &Path) -> Vec<Part> {
    let part = |dir: &Path, rel: &str| crate::lang::detect(dir).map(|language| Part {
        dir: rel.to_string(),
        language,
        packages: packages_of(dir, language),
    });
    if let Some(p) = part(src, ".") {
        return vec![p];
    }
    let mut subs: Vec<_> = fs::read_dir(src).into_iter().flatten().flatten()
        .filter(|e| e.path().is_dir() && !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        .filter_map(|e| part(&e.path(), &e.file_name().to_string_lossy()))
        .collect();
    subs.sort_by(|a, b| a.dir.cmp(&b.dir));
    subs
}

/// The packages a project asked for, so a new project from the template gets them too.
pub fn packages_of(dir: &Path, lang: Lang) -> Vec<String> {
    match lang {
        Lang::Python => match crate::project::Project::load(dir) {
            Ok(p) => p.file.requirements,
            // Not a univenv project yet: its requirements.txt, one requirement per line.
            Err(_) => fs::read_to_string(dir.join("requirements.txt")).unwrap_or_default().lines()
                .map(|l| l.split('#').next().unwrap_or("").trim())
                .filter(|l| !l.is_empty() && !l.starts_with('-'))
                .map(String::from)
                .collect(),
        },
        Lang::Javascript => {
            let Ok(text) = fs::read_to_string(dir.join("package.json")) else { return vec![] };
            // A tiny reader for the two dependency tables: names are the keys inside them.
            let mut out = Vec::new();
            for table in ["\"dependencies\"", "\"devDependencies\""] {
                if let Some(i) = text.find(table)
                    && let Some(open) = text[i..].find('{')
                    && let Some(close) = text[i + open..].find('}')
                {
                    let names = text[i + open + 1..i + open + close].split(',')
                        .filter_map(|entry| entry.split(':').next())
                        .map(|key| key.trim().trim_matches('"'))
                        .filter(|key| !key.is_empty());
                    out.extend(names.map(String::from));
                }
            }
            out
        }
        // Rust's Cargo.toml and Java's jars.toml are copied into the template as they are, and
        // a new project resolves from them: nothing to list separately.
        Lang::Rust | Lang::Java | Lang::R => vec![],
    }
}

/// Copy project `src` into a new template folder `dest`, leaving out what does not belong in a
/// template and turning the project's names into placeholders.
pub fn save(src: &Path, dest: &Path, names: &Names, description: &str) -> Result<SaveReport> {
    if dest.exists() {
        bail!("{} already exists (use --force to replace it)", dest.display());
    }
    let parts = guess_parts(src);
    if parts.is_empty() {
        bail!("{} is not a project univenv recognises (no univenv.toml, package.json, Cargo.toml, pyproject.toml or requirements.txt, here or in a sub-folder)", src.display());
    }
    let mut report = SaveReport::default();
    let walker = WalkDir::new(src).min_depth(1).sort_by_file_name().into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref())));
    for e in walker {
        let e = e?;
        let rel = e.path().strip_prefix(src)?.to_path_buf();
        let (out_rel, _) = placeholderise(&rel.to_string_lossy(), names);
        let out = dest.join(&out_rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if e.file_type().is_symlink() {
            report.left_out.push((rel, "a link (what it points at is not copied)"));
            continue;
        }
        let size = e.metadata()?.len();
        if let Some(why) = left_out_reason(e.path(), size) {
            report.left_out.push((rel, why));
            continue;
        }
        fs::create_dir_all(out.parent().unwrap_or(dest))?;
        match fs::read_to_string(e.path()) {
            Ok(text) => {
                let (t, n) = placeholderise(&text, names);
                if n > 0 {
                    report.replaced.push((PathBuf::from(&out_rel), n));
                }
                fs::write(&out, t)?;
            }
            Err(_) => {
                fs::copy(e.path(), &out)?;
            }
        }
        report.kept.push(PathBuf::from(out_rel));
    }
    // Folders emptied by leaving data out (data/raw...) keep a .gitkeep, so the layout survives.
    for e in WalkDir::new(dest).min_depth(1).into_iter().flatten().filter(|e| e.file_type().is_dir()) {
        if fs::read_dir(e.path())?.next().is_none() {
            fs::write(e.path().join(".gitkeep"), "")?;
        }
    }
    let file = TemplateFile {
        description: description.to_string(),
        next_steps: "See README.md.".to_string(),
        parts,
    };
    fs::write(dest.join(TEMPLATE_FILE), toml::to_string(&file)?)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::names;
    use crate::testutil::temp_dir;

    fn vars() -> Vars {
        Vars { names: names("Demo App"), year: "2027".into(), author: "Cole".into() }
    }

    #[test]
    fn words_only() {
        assert_eq!(replace_word("study_site and study_site_v2, xstudy_site", "study_site", "X"), ("X and study_site_v2, xstudy_site".to_string(), 1));
        assert_eq!(replace_word("import notes; notes.go()", "notes", "{{module}}").1, 2);
        let (t, n) = placeholderise("from app import x  # app", &names("app"));
        assert_eq!((t.as_str(), n), ("from app import x  # app", 0), "short names are never replaced");
    }

    #[test]
    fn instantiate_renders_and_never_overwrites() {
        let home = Home { root: temp_dir("tplhome") };
        let t = root(&home).join("python/app");
        fs::create_dir_all(t.join("src/{{module}}")).unwrap();
        fs::write(t.join(TEMPLATE_FILE), "description = \"d\"\n[[part]]\ndir = \".\"\nlanguage = \"python\"\npackages = [\"pytest\"]\n").unwrap();
        fs::write(t.join("src/{{module}}/__init__.py"), "# {{name}} by {{author}}, {{year}}\n").unwrap();
        fs::write(t.join("README.md"), "# {{name}}\n").unwrap();
        let (ts, bad) = list(&home).unwrap();
        assert!(bad.is_empty());
        assert_eq!(ts[0].id, "python/app");
        let dest = temp_dir("tpldest");
        fs::write(dest.join("README.md"), "mine").unwrap();
        let (written, skipped) = instantiate(&ts[0], &dest, &vars()).unwrap();
        assert_eq!(fs::read_to_string(dest.join("src/demo_app/__init__.py")).unwrap(), "# Demo App by Cole, 2027\n");
        assert_eq!(fs::read_to_string(dest.join("README.md")).unwrap(), "mine", "never overwrite");
        assert_eq!((written.len(), skipped.len()), (1, 1));
        assert!(!dest.join(TEMPLATE_FILE).exists());
    }

    #[test]
    fn save_leaves_out_and_renames() {
        let src = temp_dir("savesrc");
        fs::create_dir_all(src.join("src/study_site")).unwrap();
        fs::create_dir_all(src.join("data/raw")).unwrap();
        fs::create_dir_all(src.join("node_modules/x")).unwrap();
        fs::write(src.join("pyproject.toml"), "[project]\nname = \"study-site\"\n").unwrap();
        fs::write(src.join("src/study_site/main.py"), "import study_site\n").unwrap();
        fs::write(src.join("data/raw/train.csv"), "a,b\n").unwrap();
        fs::write(src.join(".env"), "TOKEN=secret").unwrap();
        fs::write(src.join(".env.example"), "TOKEN=").unwrap();
        fs::write(src.join("node_modules/x/i.js"), "").unwrap();
        let dest = temp_dir("savedest").join("python/site");
        let r = save(&src, &dest, &names("study_site"), "my site").unwrap();
        assert_eq!(fs::read_to_string(dest.join("src/{{module}}/main.py")).unwrap(), "import {{module}}\n");
        assert_eq!(fs::read_to_string(dest.join("pyproject.toml")).unwrap(), "[project]\nname = \"{{package}}\"\n");
        assert!(dest.join("data/raw/.gitkeep").exists() && !dest.join("data/raw/train.csv").exists());
        assert!(!dest.join(".env").exists() && dest.join(".env.example").exists() && !dest.join("node_modules").exists());
        assert_eq!(r.left_out.len(), 2);
        let t = load(&dest, "python/site").unwrap();
        assert_eq!((t.file.parts[0].language, t.file.description.as_str()), (Lang::Python, "my site"));
    }

    #[test]
    fn parts_and_packages() {
        let src = temp_dir("parts");
        fs::create_dir_all(src.join("backend")).unwrap();
        fs::create_dir_all(src.join("frontend")).unwrap();
        fs::write(src.join("backend/requirements.txt"), "# web\nfastapi>=0.120  # the API\n-r dev.txt\n\nuvicorn\n").unwrap();
        fs::write(src.join("frontend/package.json"), "{\n \"dependencies\": {\"react\": \"^19\", \"vite\": \"^8\"},\n \"devDependencies\": { \"eslint\": \"9\" }\n}").unwrap();
        let parts = guess_parts(&src);
        assert_eq!(parts.iter().map(|p| (p.dir.as_str(), p.language)).collect::<Vec<_>>(), [("backend", Lang::Python), ("frontend", Lang::Javascript)]);
        assert_eq!(parts[0].packages, ["fastapi>=0.120", "uvicorn"]);
        assert_eq!(parts[1].packages, ["react", "vite", "eslint"]);
    }
}
