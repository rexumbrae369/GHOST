# ADR 0008: Deny-by-default policy

Status: accepted, 2025-11-22.

Shell access is disabled by default. High-risk tools require explicit enablement, an allowlist, a sandbox, and human approval.

We rejected permissive policy with post-hoc auditing because an audit line cannot undo an exfiltration or destructive command. The cost is friction for automation authors. That friction is intentional at a privilege boundary. Low-risk tools such as workspace reads and arithmetic still use schemas and audit events, but do not require the approval round trip.
