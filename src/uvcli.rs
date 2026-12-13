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

// make an EMPTY virtual environment (no pip): univenv manages what is inside it
pub fn create_venv(venv: &Path, python: &str) -> Result<()> {
    let mut cmd = Command::new("uv");
    cmd.args(["venv", "--quiet", "--offline", "--python", python]).arg(venv);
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
     cmd.args(extra).args(requirements);
     run(cmd, &format!("install {}", requirements.join(" ")))
 }