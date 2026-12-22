# ADR-0005: Local files by default, Postgres only for shared state

Status: accepted; Postgres adapter tracked in #318

## Context

A single-node install should need nothing but the binary. State is two things: the audit log
(append-only, hash-chained) and the workspace (files tools read and write). Multi-node installs need
both to be shared, plus leader election for planner shards.

## Decision

Single node keeps the audit log as `audit.jsonl` and the workspace as a directory, both under
`$GHOST_HOME`. For high availability, the `AuditSink` and `WorkspaceManager` traits get Postgres
and object-store implementations, with leader election by `pg_advisory_lock`. Until those exist
the Helm chart runs one replica with `strategy: Recreate`, so two cores never write the same file.

## Alternatives rejected

**SQLite as the single-node store.** The first plan used it for the audit log. A JSONL file can be
verified with ordinary tools, appended with one `write` and one `fsync`, tailed with `tail -f`, and
shipped to any log pipeline. The hash chain is what gives integrity, not the database, and SQLite
would add a schema, migrations and a C dependency for no query we run. If we later need to query
runs by status or tenant, an index table can sit beside the log without replacing it.

**Postgres everywhere.** Gives one story for single and multi-node, at the price of a database
dependency for `ghost run` on a laptop.

**Embedded KV (sled, redb).** Fast, but opaque on disk and no better than a file for an append-only
chain.

## Consequences

No HA until #318. The audit log's integrity doesn't depend on the storage engine, so moving it to
Postgres later means writing the same records to a table and keeping `prev_hash` as a column.
