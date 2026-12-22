# ADR-0007: Hash-chained JSONL for the audit log

Status: accepted, 2026-12-19

## Context

The audit log is what you read after something goes wrong, and what you show someone who wasn't
there. It has to be cheap to write on every step, readable without special tools, and able to show
that nobody edited it afterward. It also has to run on a laptop with no key management.

## Decision

One JSON object per line. Each record holds its sequence number, timestamp, the SHA-256 of the
previous record, its own hash, and the event. The hash input is
`"ghost-audit-v1\0" || seq || ts || prev_hash || compact_json(event)`, with the version prefix
so a future format can't be confused with this one. Records are `fsync`ed by default.

Verification recomputes the chain and reports the first bad sequence number. `ghost trace` verifies
first and refuses to print a broken log. Opening a file for append fails closed if the existing
chain doesn't verify, so a tampered log isn't silently extended.

An append that fails stops the step before the tool runs, so there's no action without a record.
Sensitive keys are redacted before a record is built, which means the chain covers the redacted
form.

## Alternatives rejected

**Per-record signatures.** Prove origin, and an attacker with write access but not the key can't
forge records. They also need key storage and rotation, which a laptop install doesn't have. The
chain can be signed later by signing the head hash, which costs one signature per checkpoint.

**A Merkle tree or transparency log.** Gives inclusion proofs and efficient external audit; the
operational weight (a log server, witnesses) isn't justified at our scale.

**Plain logs plus file permissions.** No way to prove anything to a third party.

## Consequences

Tail truncation leaves a valid shorter chain. Operators who care should record the head hash
somewhere the service can't write. A CLI helper for exporting checkpoints is tracked in #389.
