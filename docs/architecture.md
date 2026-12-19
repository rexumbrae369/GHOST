# Architecture

GHOST divides the execution boundary by failure mode. Rust owns plans, workspace state, tool policy, sandbox profiles, event ordering, and the audit chain. Go owns HTTP, provider dialects, SSE, metrics export, and administrative endpoints.

The processes use gRPC over a Unix-domain socket. The socket is local-only, carries a versioned protocol, and has a 1 MiB frame limit before deserialization. Production event delivery uses NATS JetStream; development uses the in-process event bus.

Single-node deployments store state in SQLite. HA deployments use Postgres and advisory locks to elect planner-shard leaders. Schema changes follow expand/contract migration rules: readers accept both versions before writers emit only the new form.

Provider calls pass through the router. The router starts local, enforces privacy class and cost ceiling, applies circuit-breaker state, and records the selected rule. A `secret` request has no cloud route.
