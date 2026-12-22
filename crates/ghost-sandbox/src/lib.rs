//! GHOST sandbox.
//!
//! Native tools run under no-new-privs, rlimits, Landlock and a seccomp allowlist, applied by
//! `ghost-sandbox-exec`. WASM tools run in wasmtime with an empty import set.

pub mod native;
pub mod tools;
#[cfg(feature = "wasm")]
pub mod wasm;
#[cfg(feature = "wasm")]
pub mod wasm_tool;

pub use native::{landlock_abi_version, sandboxed_command, Layers, NativeProfile, NetPolicy, Rlimits, SandboxError};
#[cfg(feature = "wasm")]
pub use wasm::{WasmError, WasmHost, WasmLimits, WasmModule};
