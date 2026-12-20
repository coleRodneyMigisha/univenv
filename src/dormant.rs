//! Deciding what to do with idle JavaScript and Rust projects. A pure function of the facts
//! (idle days, sizes, lockfiles, pins), so every rule is unit-tested without touching anything.

use std::path::Path;

use crate::lang::Lang;
use crate::tracked::Tracked;

/// pnpm-managed = has a pnpm lockfile. Only those may have node_modules removed when dormant,
/// because only those can be put back offline from the store (`pnpm install --offline`).
pub fn is_pnpm_managed(dir: &Path) -> bool {
    dir.join("pnpm-lock.yaml").is_file()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Idle long enough to warn: removal in `days_left` days.
    Warn { days_left: i64 },
    /// Remove node_modules / cargo clean now.
    Clean,
    /// Would be cleaned, but cannot be put back offline, so only say so.
    WarnOnly(&'static str),
}

/// The facts about one project, gathered by the caller.
#[derive(Debug, Clone)]
pub struct Facts {
    pub idle_days: i64,
    /// Size of node_modules or target/ (0 = nothing to clean).
    pub removable: u64,
    pub pnpm_managed: bool,
}

pub fn decide(t: &Tracked, f: &Facts, warn_days: u64, archive_days: u64) -> Option<Action> {
    if t.pinned || f.removable == 0 || f.idle_days < warn_days as i64 {
        return None;
    }
    if f.idle_days < archive_days as i64 {
        return Some(Action::Warn { days_left: archive_days as i64 - f.idle_days });
    }
    match t.lang {
        Lang::Javascript if !f.pnpm_managed => {
            Some(Action::WarnOnly("npm project: run `univenv adopt --convert` (online) so it can be cleaned safely"))
        }
        Lang::Javascript | Lang::Rust | Lang::Java | Lang::R => Some(Action::Clean),
        Lang::Python => None, // Python is handled per package, by the pod rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn t(lang: Lang, pinned: bool) -> Tracked {
        Tracked { path: PathBuf::from("/p"), lang, pinned }
    }
    fn f(idle_days: i64, removable: u64, pnpm_managed: bool) -> Facts {
        Facts { idle_days, removable, pnpm_managed }
    }

    #[test]
    fn rules() {
        assert_eq!(decide(&t(Lang::Rust, false), &f(10, 100, false), 25, 30), None);
        assert_eq!(decide(&t(Lang::Rust, false), &f(26, 100, false), 25, 30), Some(Action::Warn { days_left: 4 }));
        assert_eq!(decide(&t(Lang::Rust, false), &f(30, 100, false), 25, 30), Some(Action::Clean));
        assert_eq!(decide(&t(Lang::Rust, true), &f(90, 100, false), 25, 30), None, "pinned");
        assert_eq!(decide(&t(Lang::Rust, false), &f(90, 0, false), 25, 30), None, "already clean");
        assert_eq!(decide(&t(Lang::Javascript, false), &f(31, 100, true), 25, 30), Some(Action::Clean));
        assert!(matches!(decide(&t(Lang::Javascript, false), &f(31, 100, false), 25, 30), Some(Action::WarnOnly(_))));
        assert_eq!(decide(&t(Lang::Java, false), &f(31, 100, false), 25, 30), Some(Action::Clean));
    }
}
