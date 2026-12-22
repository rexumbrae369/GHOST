# ADR-0010: gRPC over Unix sockets between the planes

Status: accepted, 2026-12-19

## Context

The Rust core and the Go gateway need a typed, streaming contract. Streaming is not optional: a
run produces events for seconds to minutes and the gateway forwards them as SSE. The channel also
carries approvals for high-risk steps, so who can connect matters.

## Decision

gRPC with protobuf definitions in `proto/ghost/v1`, served over a Unix domain socket. The socket is
created with mode 0600 and every request passes a `SO_PEERCRED` check that the peer's uid matches
the server's. Root is rejected too, on purpose. In Kubernetes the two containers share an
`emptyDir` for the socket and run as the same user.

Code generation uses `protox` and `tonic-prost-build` in Rust, so building doesn't need `protoc`.
`buf lint` and `buf breaking` gate the contract.

A unary call costs about 128 µs and a full streamed run about 264 µs on the test VM; both are small
next to a model call.

## Alternatives rejected

**HTTP/JSON on loopback TCP.** Familiar and debuggable with `curl`, but any local process can
connect, there's no peer identity, and streaming means SSE or WebSockets with a hand-rolled schema.

**stdin/stdout JSON-RPC with the gateway spawning the core.** Ties the lifetimes together, so
restarting the gateway kills runs in flight.

**Shared memory or a custom framing.** Faster and not worth the maintenance for traffic measured
in events per second.

## Consequences

Both sides must run on one host or in one pod. Nothing here supports a gateway on a different
machine from the core; that would need mTLS over TCP and a new ADR. `grpcurl` works against the
socket through `-unix`, which keeps debugging reasonable.
