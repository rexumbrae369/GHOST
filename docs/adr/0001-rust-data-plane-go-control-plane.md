# ADR-0001: Rust data plane, Go control plane

Status: accepted, 2026-12-19

## Context

GHOST has two kinds of work. One decides what's allowed to happen: plan validation, policy, sandbox
setup, audit. The other moves bytes: HTTP and SSE termination, provider adapters, retries, circuit
breakers, rate limits. The first has to be correct under hostile input and can't tolerate a garbage
collector pause in the middle of installing a seccomp filter. The second is mostly I/O fan-out where
a mature HTTP stack and fast iteration matter more than the last microsecond.

## Decision

Rust owns state and safety: `ghost-core`, `ghost-sandbox`, `ghost-ipc`, `ghost-cli`,
`ghost-observability`. Go owns the wire: gateway, provider adapters, router, admin tooling. They meet
at one gRPC contract in `proto/ghost/v1` over a Unix socket (ADR-0010).

The seccomp filter is built with the `seccompiler` crate. A Zig compiler for the filter was
considered as a single micro-component; it ships only if a benchmark shows a smaller filter or a
faster load than the current 618-instruction, 16 µs build, and so far there's no such benchmark
(#361). The Rust path is the default until there is.

## Alternatives rejected

**All Rust.** One language and one toolchain, but the provider layer would mean writing and
maintaining HTTP/2 client behavior, retry policy and SSE plumbing where Go's standard library
already covers it. Contributors who operate model gateways mostly know Go.

**All Go.** Landlock and seccomp are reachable from Go, but installing them between `fork` and `exec`
is awkward under the Go runtime's threading model, and the type system is weaker for the policy and
planner invariants we test with property tests.

## Consequences

Two toolchains in CI, two dependency audits (`cargo-deny` and `govulncheck`), and a protobuf contract
that has to stay compatible (`buf breaking` on every PR). In return, the safety-critical code has no
runtime that can pause or reorder it, and the gateway can be restarted or scaled without touching
the sandbox.
