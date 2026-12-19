#![no_main]
use libfuzzer_sys::fuzz_target;
fuzz_target!(|data: &[u8]| { if let Ok(policy) = serde_json::from_slice::<ghost_sandbox::NativeSandboxPolicy>(data) { let _ = ghost_sandbox::validate_native(&policy); } });
