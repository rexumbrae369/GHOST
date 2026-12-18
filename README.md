# GHOST

GHOST (Generative Hybrid Operating System Toolkit) is an OS-like user-space
toolkit. This repository currently contains a small, runnable MVP: a Rust core
and CLI for deterministic planning and workspace writes, plus a Go HTTP gateway
that calls the Rust CLI as a subprocess. It does not replace an operating system
and does not run with elevated privileges.

## Quickstart

Requirements: Rust/Cargo and Go 1.22 or newer.

```sh
GHOST="$(pwd)/target/debug/ghost"
make build
mkdir -p /tmp/ghost-demo
"$GHOST" init /tmp/ghost-demo
cd /tmp/ghost-demo
"$GHOST" plan "create a file hello.txt with hello" --provider mock
"$GHOST" run "create a file hello.txt with hello" --provider mock
cat workspace/hello.txt
```

To run the HTTP API, from the repository root use `make dev`. It listens on
`127.0.0.1:8080`; set `GHOST_ADDR` to change the address. Set
`GHOST_CORE_BIN` to select the Rust CLI executable. For example:

```sh
curl -s http://127.0.0.1:8080/health
curl -s -X POST http://127.0.0.1:8080/plan \
  -H 'Content-Type: application/json' \
  -d '{"goal":"create a file hello.txt with hello"}'
```

`ghost init [directory]` creates `ghost.yaml` and a `workspace/` directory.
`ghost run` accepts the supported mock goal `create a file <name> with <text>`.
Writes are restricted to a single file name in the workspace; absolute paths,
parent traversal, nested paths, and symlink targets are rejected. A small
`runs.jsonl` trace records the run ID, tool name, and output path, not file
contents.

## Components and current scope

- **Rust (`crates/ghost-core`, `crates/ghost-cli`)**: deterministic mock
  planner, path validation, workspace writer, CLI, and trace output.
- **Go (`services/ghost-gateway`)**: HTTP health, plan/run, run lookup and SSE,
  tools/providers listings, and basic counters at `/metrics`. Gateway-to-core
  communication is a local process invocation, not gRPC.
- **Configuration**: `examples/ghost.yaml` shows the safe mock defaults.

This MVP intentionally does not claim support for generated model planning,
approval workflows, cloud providers, shell execution, WASM, Landlock/seccomp,
gRPC/Unix-socket IPC, hash-chained audit, OpenTelemetry, or durable run/event
storage. The shell tool is not implemented. Do not treat the current path checks
as a defense against concurrent hostile processes modifying the workspace.

## Build and tests

```sh
make build
make test
```
