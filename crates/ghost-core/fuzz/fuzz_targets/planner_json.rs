#![no_main]
//! Model output is untrusted input. Nothing in the planner's parse and validate path may panic,
//! and anything it accepts must satisfy the invariants the executor relies on.

use std::sync::{Arc, OnceLock};

use ghost_core::planner::SchemaPlanner;
use ghost_core::{MockProvider, ToolRegistry};
use libfuzzer_sys::fuzz_target;

fn planner() -> &'static SchemaPlanner {
    static P: OnceLock<SchemaPlanner> = OnceLock::new();
    P.get_or_init(|| {
        SchemaPlanner::new(Arc::new(MockProvider::heuristic()), Arc::new(ToolRegistry::with_builtin())).expect("planner")
    })
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    if let Ok(plan) = planner().validate_text(text) {
        assert!(!plan.steps.is_empty() && plan.steps.len() <= 32);
        let mut ids: Vec<_> = plan.steps.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), plan.steps.len(), "duplicate step ids got through");
    }
});
