#![no_main]
//! Policy files are operator input, tool names and arguments are model input. Loading a policy
//! and authorizing against it must never panic, and high-risk tools must never be plain-allowed.

use arbitrary::Arbitrary;
use ghost_core::policy::{AuthRequest, PolicyEngine, RulePolicy};
use ghost_core::types::{Decision, Privacy, Risk};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Input<'a> {
    policy: &'a str,
    tool: &'a str,
    risk: u8,
    privacy: u8,
}

fuzz_target!(|i: Input<'_>| {
    let Ok(policy) = RulePolicy::from_json(i.policy) else { return };
    let risk = match i.risk % 3 { 0 => Risk::Low, 1 => Risk::Medium, _ => Risk::High };
    let privacy = match i.privacy % 3 { 0 => Privacy::Public, 1 => Privacy::Sensitive, _ => Privacy::Secret };
    let args = serde_json::Value::Null;
    let d = policy.authorize(&AuthRequest { tool: i.tool, risk, privacy, args: &args });
    if risk == Risk::High {
        assert!(!matches!(d, Decision::Allow { .. }), "high-risk tool was plain-allowed");
    }
    assert_eq!(d, policy.authorize(&AuthRequest { tool: i.tool, risk, privacy, args: &args }), "non-deterministic");
});
