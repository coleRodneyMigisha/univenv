//! Rust projects: there is nothing to share (the downloaded crates are already shared, once, in
//! ~/.cargo/registry), but target/ holds gigabytes of build output. A dormant project's target/
//! is removed with `cargo clean`; the next `cargo build` recreates it, offline.

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// `cargo clean` in `dir`; returns the bytes freed.
pub fn clean(dir: &Path) -> Result<u64> {
    let size = crate::tracked::dir_size(&dir.join("target"));
    if size == 0 {
        return Ok(0);
    }
    let status = Command::new("cargo").arg("clean").arg("--quiet").current_dir(dir).status()
        .context("cannot run cargo")?;
    if !status.success() {
        bail!("cargo clean failed in {}", dir.display());
    }
    Ok(size)
}
