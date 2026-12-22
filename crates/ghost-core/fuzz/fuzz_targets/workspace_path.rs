#![no_main]
//! No input path may normalize to something that can leave the workspace root.

use ghost_core::workspace::normalize_rel;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else { return };
    if let Ok(parts) = normalize_rel(s) {
        let joined = std::path::Path::new("/jail").join(parts.join("/"));
        assert!(joined.starts_with("/jail"));
        for p in parts {
            assert!(p != ".." && p != "." && !p.is_empty() && !p.contains(['/', '\\', '\0']));
        }
    }
});
