//! Rust projects: there is nothing to share (the downloaded crates are already shared, once, in
//! ~/.cargo/registry), but target/ holds gigabytes of build output. A dormant project's target/
//! is removed; the next `cargo build` recreates it, offline.

use anyhow::{Context, Result};
use std::path::Path;

/// Delete `dir`/target and nothing else; returns the bytes freed.
/// Not `cargo clean`: that deletes whatever CARGO_TARGET_DIR or a config file names as the target folder,
/// which can be shared with other projects. A linked target/ loses only the link.
pub fn clean(dir: &Path) -> Result<u64> {
    let target = dir.join("target");
    let size = crate::tracked::dir_size(&target);
    if size == 0 {
        return Ok(0);
    }
    std::fs::remove_dir_all(&target).with_context(|| format!("cannot remove {}", target.display()))?;
    Ok(size)
}
