//! `univenv start`: the menu and the small decisions around it. The copying is template.rs; setting
//! up each part's environment is done by the same code as `univenv new` / `add` (see main.rs).

use anyhow::{Context, Result, bail};
use std::io::{BufRead, Write};
use std::path::Path;

use crate::lang::Lang;
use crate::template::Template;

/// A folder may be used if it is empty. With `force`, files already there are kept (never overwritten).
pub fn check_empty(dir: &Path, force: bool) -> Result<()> {
    let mut entries = std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    if entries.next().is_some() && !force {
        bail!("{} is not empty; `univenv start` is for new projects (use --force to add a template \
               around existing files: nothing is ever overwritten)", dir.display());
    }
    Ok(())
}

/// The templates the menu offers: all, or only those whose first part is in `lang`
/// (a template's group folder is normally its language, but "web/fullstack" mixes two).
pub fn offer(all: &[Template], lang: Option<Lang>) -> Vec<&Template> {
    all.iter().filter(|t| lang.is_none_or(|l| t.file.parts.iter().any(|p| p.language == l))).collect()
}

/// Show a numbered menu and read a choice. Asks again on a bad answer; empty input or "q" quits.
pub fn choose<'a>(offered: &[&'a Template], input: &mut dyn BufRead, out: &mut dyn Write) -> Result<&'a Template> {
    if offered.is_empty() {
        bail!("no templates found: `univenv template list` shows where they live");
    }
    if offered.len() == 1 {
        return Ok(offered[0]);
    }
    writeln!(out, "What are you starting?")?;
    for (i, t) in offered.iter().enumerate() {
        writeln!(out, "  {:>2}  {:<22} {}", i + 1, t.id, t.file.description)?;
    }
    loop {
        write!(out, "number (Enter to cancel): ")?;
        out.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 || line.trim().is_empty() || line.trim() == "q" {
            bail!("cancelled; nothing was created");
        }
        match line.trim().parse::<usize>() {
            Ok(n) if (1..=offered.len()).contains(&n) => return Ok(offered[n - 1]),
            _ => writeln!(out, "please type a number from 1 to {}", offered.len())?,
        }
    }
}

/// Who you are, for {{author}}: git's user.name, else the login name.
pub fn author() -> String {
    std::process::Command::new("git").args(["config", "user.name"]).output().ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "you".into())
}

/// The calendar year of a unix time (days-to-civil conversion, valid for any date after 1970).
pub fn year_of(unix: i64) -> i64 {
    let days = unix.div_euclid(86_400) + 719_468; // days since 0000-03-01
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(month <= 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::{Part, TemplateFile};
    use crate::testutil::temp_dir;

    fn t(id: &str, lang: Lang) -> Template {
        Template { id: id.into(), dir: "/x".into(), file: TemplateFile {
            description: format!("{id} things"), next_steps: String::new(),
            parts: vec![Part { dir: ".".into(), language: lang, packages: vec![] }] } }
    }

    #[test]
    fn menu() {
        let all = vec![t("python/app", Lang::Python), t("rust/app", Lang::Rust), t("python/ml", Lang::Python)];
        assert_eq!(offer(&all, Some(Lang::Python)).len(), 2);
        let mut out = Vec::new();
        let chosen = choose(&offer(&all, None), &mut "9\nx\n3\n".as_bytes(), &mut out).unwrap();
        assert_eq!(chosen.id, "python/ml");
        let shown = String::from_utf8(out).unwrap();
        assert!(shown.contains(" 2  rust/app") && shown.contains("from 1 to 3"));
        assert!(choose(&offer(&all, None), &mut "\n".as_bytes(), &mut Vec::new()).is_err());
        assert_eq!(choose(&offer(&all, Some(Lang::Rust)), &mut "".as_bytes(), &mut Vec::new()).unwrap().id, "rust/app");
    }

    #[test]
    fn empty_rule_and_year() {
        let d = temp_dir("start");
        check_empty(&d, false).unwrap();
        std::fs::write(d.join("x"), "").unwrap();
        assert!(check_empty(&d, false).is_err());
        check_empty(&d, true).unwrap();
        assert_eq!(year_of(0), 1970);
        assert_eq!(year_of(1_798_761_599), 2026); // 2026-12-31 23:59:59 UTC
        assert_eq!(year_of(1_798_761_600), 2027); // 2027-01-01 00:00:00 UTC
    }
}
