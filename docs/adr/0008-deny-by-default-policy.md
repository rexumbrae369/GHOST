# ADR-0008: Deny-by-default policy engine with first-match rules

Status: accepted, 2026-12-19

## Context

Every plan step names a tool the model chose. The decision whether to run it has to be predictable
by someone reading the policy file, and the same file must give the same answer every time, because
we replay runs in tests and incidents.

## Decision

A `RulePolicy` is an ordered list of rules. Each rule has an id, a tool pattern (an exact name or
`prefix.*`), an effect (`allow`, `deny`, `require_approval`), a maximum risk, and optionally a
maximum privacy level. The first matching rule decides. If nothing matches, the answer is deny, and
the decision records the rule id (`default-deny` when none matched), which is what `ghost trace`
prints next to every step.

High-risk tools can't be auto-allowed: an `allow` rule that matches a high-risk call is downgraded
to `require_approval`. The shell tool therefore needs three separate acts to run (enable it in
config, add an allowlist, add a policy rule) and a human decision per call.

The engine is a pure function of the rules and the request; property tests check that it's
deterministic, that an empty rule list denies everything, and that no rule set can produce a plain
`allow` for a high-risk call.

## Alternatives rejected

**Allow by default with a blocklist.** Every new tool becomes live the moment it is registered, and
the blocklist grows by incident.

**Open Policy Agent with Rego.** More expressive, and the right call if policies need joins against
external data. For a first-match list over tool, risk and privacy, Rego adds an interpreter, a
second language to learn, and a larger fuzz surface. The `PolicyEngine` trait is the seam if that
changes.

**Per-tool flags in code.** Can't be audited or changed without a rebuild.

## Consequences

The policy language is small on purpose. Rules can't inspect arguments yet; argument-level
constraints live in each tool's schema and sandbox.
