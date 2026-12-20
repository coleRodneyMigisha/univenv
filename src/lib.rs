//! univenv: one shared store of Python packages ("pods") for every project on this computer,
//! plus JavaScript (through pnpm), Java jars (through Coursier), Rust build folders, and templates.
//!
//! The library holds all the logic; src/main.rs is only the command line on top of it.

pub mod adopt;
pub mod distinfo;
pub mod dormant;
pub mod doctor;
pub mod gc;
pub mod home;
pub mod javaproj;
pub mod rproj;
pub mod jsproj;
pub mod lang;
pub mod names;
pub mod pod;
pub mod project;
pub mod rustproj;
pub mod start;
pub mod template;
pub mod tracked;
pub mod uvcli;
pub mod venv;

#[cfg(test)]
mod testutil;

/// 1536 -> "1.5 KB", 7_540_000_000 -> "7.5 GB" (powers of 1000, like `du -h --si`).
pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{n} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn human_bytes() {
        assert_eq!(super::human_bytes(999), "999 B");
        assert_eq!(super::human_bytes(1536), "1.5 KB");
        assert_eq!(super::human_bytes(7_540_000_000), "7.5 GB");
    }
}
