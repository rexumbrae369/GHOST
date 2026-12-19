# RFC 0003: WASM tool ABI v2

## Summary

Adopt a WIT world with explicit request, response, error, clock, and bounded stream types.

## Motivation

The first ABI exposes JSON bytes and leaves capability discovery outside the contract. That makes review of a tool's requested host functions harder than it should be.

## Design

Tools declare a WIT world. The host supplies no filesystem, network, or process interface unless policy selects a capability set. Requests carry a run ID and schema-validated arguments. Responses have bounded output and an explicit error variant.

## Alternatives

Keep JSON bytes, or embed a language runtime. We reject both: JSON bytes conceal the interface, while embedded runtimes widen the attack surface.

## Rollout and rollback

The host supports v1 and v2 during migration. A per-workspace policy chooses v2. Rollback selects v1 without changing existing audit records.
