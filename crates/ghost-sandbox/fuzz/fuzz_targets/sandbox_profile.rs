#![no_main]
//! Profiles arrive as JSON on the helper's command line. Parsing one and compiling its seccomp
//! filter must never panic, whatever the contents.

use ghost_sandbox::native::{build_filters, NativeProfile};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    if let Ok(profile) = serde_json::from_str::<NativeProfile>(text) {
        let _ = build_filters(&profile);
    }
});
