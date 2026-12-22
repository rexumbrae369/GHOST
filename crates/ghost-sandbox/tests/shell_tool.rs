#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::Arc;

use ghost_core::tool::{Tool, ToolContext};
use ghost_core::{MemoryWorkspace, Risk, SandboxTier};
use ghost_sandbox::native::{system_read_paths, NativeProfile, NetPolicy};
use ghost_sandbox::tools::Shell;
use serde_json::json;

fn ctx() -> ToolContext {
    ToolContext { run_id: "r".into(), workspace: Arc::new(MemoryWorkspace::new()) }
}

fn shell() -> Shell {
    let profile = NativeProfile { read_paths: system_read_paths(), ..NativeProfile::default() };
    let allow: Vec<PathBuf> =
        ["/usr/bin/echo", "/usr/bin/cat"].iter().map(PathBuf::from).filter(|p| p.exists()).collect();
    Shell::new(allow, profile)
}

#[test]
fn metadata() {
    let s = shell();
    assert_eq!((s.name(), s.risk(), s.sandbox_tier()), ("shell", Risk::High, SandboxTier::Native));
}

#[tokio::test]
async fn runs_an_allowlisted_program_under_the_sandbox() {
    let out = shell().execute(&ctx(), json!({ "program": "echo", "args": ["hello", "sandbox"] })).await.unwrap();
    assert_eq!(out["exit_code"], 0, "{out}");
    assert_eq!(out["stdout"], "hello sandbox\n");
}

#[tokio::test]
async fn programs_outside_the_allowlist_and_path_tricks_are_refused() {
    for p in ["sh", "bash", "/usr/bin/echo", "../usr/bin/echo", "echo ; id"] {
        let r = shell().execute(&ctx(), json!({ "program": p })).await;
        assert!(r.is_err(), "{p} must be refused");
    }
}

#[tokio::test]
async fn the_sandbox_applies_to_the_child() {
    // /etc/passwd isn't in the read paths, so cat can't open it.
    let out = shell().execute(&ctx(), json!({ "program": "cat", "args": ["/etc/passwd"] })).await.unwrap();
    assert_ne!(out["exit_code"], 0, "{out}");
    assert!(out["stderr"].as_str().unwrap().contains("Permission denied"), "{out}");
    assert_eq!(out["stdout"], "");
}

#[tokio::test]
async fn setup_failure_is_an_error_not_an_unsandboxed_run() {
    let profile = NativeProfile {
        write_paths: vec![PathBuf::from("/definitely/not/here")],
        net: NetPolicy::None,
        ..NativeProfile::default()
    };
    let s = Shell::new(vec![PathBuf::from("/usr/bin/echo")], profile);
    let err = s.execute(&ctx(), json!({ "program": "echo", "args": ["leaked"] })).await.unwrap_err();
    assert!(err.to_string().contains("sandbox setup failed"), "{err}");
}
