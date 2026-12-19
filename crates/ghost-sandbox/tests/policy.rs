use ghost_sandbox::{validate_native, NativeSandboxPolicy, SandboxError, WasmSandboxPolicy};
use proptest::prelude::*;
use std::path::PathBuf;

proptest! {
    #[test]
    fn traversal_is_never_a_valid_jail_path(segment in "[a-z]{1,10}") {
        let mut policy = NativeSandboxPolicy::default();
        policy.read_write_paths.insert(PathBuf::from(format!("/srv/ghost/../{segment}")));
        prop_assert!(matches!(validate_native(&policy), Err(SandboxError::InvalidPath(_))));
    }
}

#[test] fn wasm_requires_explicit_io() { let p = WasmSandboxPolicy::default(); assert!(!p.network_enabled); assert!(!p.filesystem_enabled); }
