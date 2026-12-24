//! the layout of a virtual environment: which Python it uses, and where its site-packages is

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};


/// "3.14" from a venv's pyvenv.cfg ("version_info = 3.14.4.final.0" or "version = 3.14.4")
pub fn venv_python_version(venv: &Path) -> Result<String> {
    let cfg = fs::read_to_string(venv.join("pyvenv.cfg")).with_context(|| format!("{} is not a virtual environmentv(no pyvenv.cfg)", venv.display()))?;
    for line in cfg.lines() {
        if let Some((k, v)) = line.split_once('=') && matches!(k.trim(), "version_info" | "version") {
            let mut parts = v.trim().split('.');
            if let (Some(major), Some(minor)) = (parts.next(), parts.next()) {
                return Ok(format!("{major}.{minor}"));
            }
        }
    }
    bail!("no Python version in {}/pyenv.cfg", venv.display())
}

/// venv/lib/pythonX.Y/site-packages
pub fn venv_site(venv: &Path) -> Result<PathBuf> {
    let site = venv.join("lib").join(format!("python{}", venv_python_version(venv)?)).join("site-packages");
    if !site.is_dir() {
        bail!("{} does not exist", site.display());
    }
    // univenv deletes and writes in these two: a link to somewhere else would take that along
    let root = venv.canonicalize()?;
    for dir in [site.clone(), venv.join("bin")] {
        if dir.canonicalize().is_ok_and(|real| !real.starts_with(&root)) {
            bail!("{} is a link that leaves the venv: univenv will not write through it (delete the venv and run `univenv sync`)", dir.display());
        }
    }
    Ok(site)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_dir;

    #[test]
    fn python_version_from_pyvenv_cfg() {
        let v = temp_dir("pyvenv");
        fs::write(v.join("pyvenv.cfg"), "home = /usr/bin\nversion_info = 3.14.4.final.0\n").unwrap();
        assert_eq!(venv_python_version(&v).unwrap(), "3.14");
        fs::write(v.join("pyvenv.cfg"), "home = /usr/bin\nversion = 3.11.16\n").unwrap();
        assert_eq!(venv_python_version(&v).unwrap(), "3.11");
    }
}