//! talking to uv
//! univenv does not resolve versions, or download anything itself: uv does that very well, from its cache in ~/.cache/uv
//! univenv only decides WHERE the results live


use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;


// run a uv commmand; on failure, show uv's own error message
fn run(mut cmd: Command, what: &str) -> Result<()> {
    let out = cmd.output().with_context(|| format!("could not start uv to {what} (is uv installed?"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if err.contains("offline") || err.contains("network") {
            "\nhint: package is not in uv's cache. Connect to the internet and add --online."
        } else {
            ""
        };
        bail!("uv failed to {what}:\n{}{hint}", err.trim());
    }
    Ok(())
}

/// univenv.toml can come with a cloned folder, and uv RUNS whatever file `--python` points at: allow a version
/// ("3.14", "pypy@3.11") or the full path of an interpreter that is not part of the project
fn check_python(project: &Path, python: &str) -> Result<()> {
    if !python.contains('/') && !python.starts_with('-') {
        return Ok(());
    }
    let p = Path::new(python);
    let inside = match (p.canonicalize(), project.canonicalize()) {
        (Ok(a), Ok(b)) => a.starts_with(b),
        _ => true,
    };
    let climbs = p.components().any(|c| c == std::path::Component::ParentDir);
    if !p.is_absolute() || p.starts_with("/proc") || climbs || inside {
        bail!("python = {python:?}: give a version like \"3.14\", or the full path of an interpreter outside the project");
    }
    Ok(())
}

// make an EMPTY virtual environment (no pip): univenv manages what is inside it
pub fn create_venv(project: &Path, venv: &Path, python: &str) -> Result<()> {
    check_python(project, python)?;
    let venv = std::path::absolute(venv)?;
    let mut cmd = Command::new("uv");
    // uv also takes a bare name ("tools") as a file or folder where it runs, and looks for a .venv and settings there: not in a cloned folder
    cmd.args(["venv", "--quiet", "--offline", "--python", python]).arg(venv).current_dir("/");
    run(cmd, &format!("create a Python {python} environment"))
}

/*
 * resolve `requirements` and install them, with all their dependencies, into the plain folder `target`, for the interpreter `python_exe`
 * files are copied (not linked to uv's cache) so the pods univenv makes from them are independent of uv's cache
 */
 pub fn install_into(target: &Path, python_exe: &Path, requirements: &[String], extra: &[String], online: bool) -> Result<()> {
     let mut cmd = Command::new("uv");
     cmd.args(["pip", "install", "--quiet", "--no-progress", "--link-mode", "copy", "--target"]).arg(target).arg("--python").arg(python_exe);
     if !online {
         cmd.arg("--offline");
     }
     // after "--" nothing is read as an option: the requirements come from the project's own files
     cmd.args(extra).arg("--").args(requirements);
     run(cmd, &format!("install {}", requirements.join(" ")))
 }