# ADR-0003: wasmtime over wasmer for WASM tools

Status: accepted, 2026-12-19

## Context

WASM tools are the isolation tier for code we want to run with no host access at all. The runtime
has to enforce limits on CPU, wall-clock time and memory, support typed interfaces so tool authors
aren't hand-rolling pointer arithmetic, and have a security process we can depend on.

## Decision

Use wasmtime with the component model. Tools implement one WIT export,
`run: func(input: string) -> result<string, string>`, and the host instantiates them against an
empty linker, so a component that imports WASI or anything else fails to instantiate. Limits:
fuel for instructions, an epoch deadline (a 10 ms ticker thread) for wall-clock time, and
`StoreLimits` for memory and tables. Defaults are 500 million fuel units, 5 s, and 64 MiB.

A warm call to a trivial component takes about 17 µs on the test VM.

## Alternatives rejected

**wasmer.** Capable, and its multiple compiler backends are attractive. We didn't prototype with it:
wasmtime is the reference implementation for the component model and WIT, the empty-linker guarantee
is the property we test hardest, and a second runtime would mean a second set of limit semantics to
verify. Revisit if wasmer's component support and limit controls match for our tests.

**An interpreter such as wasmi.** Smaller attack surface and no JIT, but an interpreter is
much slower on compute-heavy tools, and it lacks the component model we want for typed interfaces.

**Plain core modules with a hand-written ABI.** Avoids the component toolchain but pushes memory
layout bugs into every tool.

## Consequences

wasmtime is a large dependency and dominates build time; the `wasm` cargo feature lets native-only
builds and the sandbox fuzz target skip it. The JIT maps executable memory, so a systemd unit can't
set `MemoryDenyWriteExecute`. The ABI will change; RFC-0002 covers the proposed successor.
