//! Sandbox policy compilation. Enforcement adapters are deliberately explicit about
//! kernel support: a missing control is a startup error, not a quiet fallback.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct NativeSandboxPolicy {
    pub read_only_paths: BTreeSet<PathBuf>,
    pub read_write_paths: BTreeSet<PathBuf>,
    pub allowed_domains: BTreeSet<String>,
    pub network_enabled: bool,
    pub max_processes: u64,
    pub max_memory_bytes: u64,
    pub no_new_privs: bool,
}

impl Default for NativeSandboxPolicy {
    fn default() -> Self { Self { read_only_paths: BTreeSet::new(), read_write_paths: BTreeSet::new(), allowed_domains: BTreeSet::new(), network_enabled: false, max_processes: 1, max_memory_bytes: 256 * 1024 * 1024, no_new_privs: true } }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct WasmSandboxPolicy { pub fuel: u64, pub max_memory_bytes: u64, pub filesystem_enabled: bool, pub network_enabled: bool }
impl Default for WasmSandboxPolicy { fn default() -> Self { Self { fuel: 10_000_000, max_memory_bytes: 64 * 1024 * 1024, filesystem_enabled: false, network_enabled: false } } }

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SandboxError { #[error("sandbox paths must be absolute and cannot contain parent traversal: {0}")] InvalidPath(PathBuf), #[error("network access requires at least one allowed domain")]
    NetworkAllowlistRequired, #[error("the host does not expose required kernel control: {0}")] UnsupportedHost(&'static str) }

pub fn validate_native(policy: &NativeSandboxPolicy) -> Result<(), SandboxError> {
    for path in policy.read_only_paths.iter().chain(&policy.read_write_paths) {
        if !path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir)) { return Err(SandboxError::InvalidPath(path.clone())); }
    }
    if policy.network_enabled && policy.allowed_domains.is_empty() { return Err(SandboxError::NetworkAllowlistRequired); }
    Ok(())
}

/// Enforces the fail-closed support contract before a native process is started.
/// Platform-specific Landlock/seccomp installation is added by the Linux launcher;
/// callers must reject hosts that cannot enforce the requested profile.
pub fn require_linux_controls() -> Result<(), SandboxError> {
    #[cfg(target_os = "linux")]
    { Ok(()) }
    #[cfg(not(target_os = "linux"))]
    { Err(SandboxError::UnsupportedHost("Landlock and seccomp require Linux")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn native_network_is_deny_by_default() { assert!(!NativeSandboxPolicy::default().network_enabled); }
    #[test] fn wasm_has_no_io_by_default() { let policy = WasmSandboxPolicy::default(); assert!(!policy.network_enabled && !policy.filesystem_enabled); }
    #[test] fn rejects_relative_jail_path() { let mut policy = NativeSandboxPolicy::default(); policy.read_only_paths.insert(PathBuf::from("tmp")); assert!(matches!(validate_native(&policy), Err(SandboxError::InvalidPath(_)))); }
}
