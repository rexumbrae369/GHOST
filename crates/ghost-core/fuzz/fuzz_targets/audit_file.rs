#![no_main]
//! An audit file can be handed to us by anyone with disk access. Verifying it must never panic,
//! and a file that verifies must start at seq 0 from the genesis hash (checked inside verify).

use ghost_core::audit::{verify_records, AuditRecord};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let mut records = Vec::new();
    for line in text.lines().take(256) {
        match serde_json::from_str::<AuditRecord>(line) {
            Ok(r) => records.push(r),
            Err(_) => return,
        }
    }
    let _ = verify_records(&records);
});
