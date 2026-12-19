# ADR 0005: SQLite default, Postgres for HA

Status: accepted, 2025-11-14.

Single-node GHOST uses SQLite. HA deployments use Postgres and advisory locks for planner-shard leadership.

We rejected Postgres-only installation because it turns a local control-plane deployment into a database project before a user has run a task. We rejected SQLite for HA because distributed writer coordination and failover need a shared transactional store. Migrations use expand/contract steps so different rollout generations can coexist during a zero-downtime update.
