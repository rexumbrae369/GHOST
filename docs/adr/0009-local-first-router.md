# ADR-0009: Local-first model routing with privacy levels

Status: accepted; router implementation tracked in #231

## Context

Plans can contain private data: file contents, credentials a tool surfaced, internal hostnames.
Most orchestration stacks route to a hosted model by default and treat privacy as a deployment
checklist item. A privacy rule that lives in a wiki page isn't enforced by anything.

## Decision

Every run carries a privacy level: `public`, `sensitive` or `secret`. The router, written in Go
in the gateway, applies these rules in order and logs the rule that decided:

1. `secret` never leaves the node: only local providers (Ollama, or any provider declared local).
2. Local providers are tried first for everything else.
3. A cloud provider is used only when the workspace has opted in and the run's privacy allows it.
4. A per-run cost ceiling stops routing to paid providers when the estimate exceeds it.
5. Failures walk a fallback chain behind a circuit breaker per provider.

The core enforces the same boundary from its side: an unset privacy level on the wire becomes
`secret`, and a refusal comes back as `PERMISSION_DENIED`, which the planner reports as a privacy
violation.

## Alternatives rejected

**Cloud-first with local fallback.** Optimizes plan quality and gives the worst failure mode: the
first request containing private data goes out before anyone notices.

**Cost-first routing.** The cheapest provider changes weekly, and cost is a poor proxy for where
data is allowed to go.

**Privacy as a provider property only.** Doesn't let one workspace hold both public and secret
runs.

## Consequences

Plan quality on local models is lower than on frontier hosted ones, and the default favors
privacy over quality. Operators who accept the trade-off opt in per workspace. Until #231 lands,
only the mock provider and the gRPC provider interface exist in this repository.
