//! Is this firmware an official release? Recorded at build time (see `crates/ui/build.rs`).
//!
//! An indicator, not tamper-proofing: anyone building from source could change it. A real
//! guarantee needs signed release images (ADR-0006, ADR-0013); until then exam mode states what
//! the build itself knows, honestly.

/// What kind of build this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// Exactly the latest release tag, with no local changes.
    OfficialLatest { tag: &'static str },
    /// A release tag, but not the latest one.
    OldRelease { tag: &'static str, latest: &'static str },
    /// Anything else: a development commit, or local changes.
    Development { commit: &'static str, modified: bool },
    /// Not built from a git checkout.
    Unknown,
}

pub const COMMIT: &str = env!("PRISME_COMMIT");
const DIRTY: &str = env!("PRISME_DIRTY");
const TAG: &str = env!("PRISME_TAG");
const LATEST: &str = env!("PRISME_LATEST_RELEASE");

/// Classify a build from its git facts (pure, for tests).
pub fn classify(commit: &'static str, dirty: bool, tag: &'static str, latest: &'static str) -> Build {
    if commit.is_empty() {
        Build::Unknown
    } else if dirty || tag.is_empty() || !tag.starts_with('v') {
        Build::Development { commit, modified: dirty }
    } else if tag == latest {
        Build::OfficialLatest { tag }
    } else {
        Build::OldRelease { tag, latest }
    }
}

/// This build.
pub fn this() -> Build {
    classify(COMMIT, !DIRTY.is_empty(), TAG, LATEST)
}

impl Build {
    /// Fit for an exam: the latest official release, unmodified.
    pub fn is_official(&self) -> bool {
        matches!(self, Build::OfficialLatest { .. })
    }

    /// One line for the screen.
    pub fn describe(&self) -> alloc::string::String {
        match self {
            Build::OfficialLatest { tag } => alloc::format!("Official release {tag}"),
            Build::OldRelease { tag, latest } => alloc::format!("Release {tag}, not the latest ({latest})"),
            Build::Development { commit, modified: true } => alloc::format!("Development build {commit}, modified"),
            Build::Development { commit, .. } => alloc::format!("Development build {commit}"),
            Build::Unknown => "Unknown build".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_clean_release_is_official() {
        assert!(classify("abc", false, "v1.2.0", "v1.2.0").is_official());
        assert_eq!(classify("abc", false, "v1.1.0", "v1.2.0"), Build::OldRelease { tag: "v1.1.0", latest: "v1.2.0" });
        assert_eq!(classify("abc", true, "v1.2.0", "v1.2.0"), Build::Development { commit: "abc", modified: true });
        assert_eq!(classify("abc", false, "", "v1.2.0"), Build::Development { commit: "abc", modified: false });
        assert_eq!(classify("", false, "", ""), Build::Unknown);
        assert!(!classify("abc", false, "", "").is_official());
    }
}
