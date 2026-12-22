//! Compiles the protobuf definitions with `protox` (pure Rust), so building needs no `protoc`.
//!
//! The crate carries its own copy under `proto/` so it builds from crates.io. The repository's
//! top-level `proto/` is the source of truth for buf and the Go code; `just proto-check` and CI fail
//! if the two diverge. Inside the repository the top-level copy wins, so edits take effect at once.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let workspace_copy = manifest.join("../../proto");
    let root =
        if workspace_copy.join("ghost/v1/plan.proto").is_file() { workspace_copy } else { manifest.join("proto") };
    let files = ["plan", "run", "provider", "tool", "audit"].map(|n| root.join(format!("ghost/v1/{n}.proto")));
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    let fds = protox::compile(files, [&root])?;
    tonic_prost_build::configure().build_transport(false).compile_fds(fds)?;
    Ok(())
}
