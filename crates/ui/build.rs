//! Build information for the exam-mode check: which commit this is, whether the tree had local
//! changes, and whether it is exactly the latest release tag. Read from git at build time; a
//! build outside a git checkout reports "unknown".

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let root = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    // Rebuild when the commit, the tags or the index change.
    for f in [".git/HEAD", ".git/index", ".git/refs/tags", ".git/packed-refs"] {
        println!("cargo:rerun-if-changed={}", root.join(f).display());
    }
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).map(|s| !s.is_empty()).unwrap_or(true);
    let tag = git(&["describe", "--tags", "--exact-match", "HEAD"]).unwrap_or_default();
    // Latest release: the highest version tag (v1.2.3).
    let latest = git(&["tag", "--list", "v*", "--sort=-v:refname"])
        .and_then(|t| t.lines().next().map(str::to_string))
        .unwrap_or_default();
    println!("cargo:rustc-env=PRISME_COMMIT={commit}");
    println!("cargo:rustc-env=PRISME_DIRTY={}", if dirty { "1" } else { "" });
    println!("cargo:rustc-env=PRISME_TAG={tag}");
    println!("cargo:rustc-env=PRISME_LATEST_RELEASE={latest}");
}
