//! Metric names and redaction boundaries shared by core services.
pub const RUNS_TOTAL: &str = "runs_total";
pub const TOOL_CALLS_TOTAL: &str = "tool_calls_total";
pub const POLICY_DENIALS_TOTAL: &str = "policy_denials_total";
pub const SANDBOX_ESCAPES_TOTAL: &str = "sandbox_escapes_total";

pub fn redact_field(key: &str, value: &str) -> String {
    let sensitive = ["authorization", "token", "password", "secret", "api_key"];
    if sensitive.iter().any(|needle| key.to_ascii_lowercase().contains(needle)) { "[REDACTED]".into() } else { value.into() }
}

#[cfg(test)] mod tests { #[test] fn removes_tokens() { assert_eq!(super::redact_field("Authorization", "Bearer x"), "[REDACTED]"); } }
