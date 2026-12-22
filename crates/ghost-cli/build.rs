//! Embeds the short git SHA for `ghost --version`. Release builds set `GHOST_GIT_SHA`; local
//! builds ask git; a tarball build with neither reports `unknown` rather than inventing a hash.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=GHOST_GIT_SHA");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    let sha = std::env::var("GHOST_GIT_SHA")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short=7", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_owned())
        })
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=GHOST_GIT_SHA={sha}");
}
