# ADR 0009: Local-first router

Status: accepted, 2025-11-25.

The router considers healthy local providers before remote providers. Cloud access requires workspace opt-in; `secret` requests never leave the node.

We rejected provider-default routing because privacy policy cannot be delegated to adapter configuration. Routing records the policy ID, rule ID, cost estimate, and selection reason. Local execution can be unavailable or lower quality for some models, so callers may choose a cloud route for public or sensitive data. That choice is visible in the run record.
