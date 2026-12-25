<p align="center">
  <img src="docs/assets/hero.svg" alt="GHOST: a goal passes through the planner, policy, sandbox and audit log; a router tries local providers first" width="100%">
</p>

<p align="center"><strong>Generative plans, sandboxed execution, local-first routing</strong></p>

<p align="center">
  <a href="https://github.com/rexumbrae369/GHOST/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/rexumbrae369/GHOST/ci.yml?branch=main&label=ci"></a>
  <a href="https://github.com/rexumbrae369/GHOST/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/rexumbrae369/GHOST?label=release"></a>
  <a href="https://crates.io/crates/ghost-cli"><img alt="crates.io" src="https://img.shields.io/crates/v/ghost-cli?label=crates.io"></a>
  <a href="https://pkg.go.dev/github.com/ghost-tools/ghost"><img src="https://img.shields.io/badge/go%20module-v0.4.2-00ADD8" alt="Go module version"></a>
  <a href="docs/security.md#supply-chain"><img alt="SLSA level 3" src="https://slsa.dev/images/gh-badge-level3.svg"></a>
</p>

<p align="center">
  <a href="https://ghost.olzycorp.workers.dev">
    <img
      alt="CLICK HERE Fun Fact: GHOST was this before the idea changed -- GHOST"
      src="https://readme-typing-svg.demolab.com?font=Fira+Code&amp;weight=600&amp;size=20&amp;pause=900&amp;color=7C3AED&amp;center=true&amp;vCenter=true&amp;width=920&amp;lines=CLICK+HERE+%F0%9F%91%BB+Fun+Fact%3A+GHOST+was+this+before+the+idea+changed+--+GHOST;Click+to+open+GHOST+%E2%86%92"
    />
  </a>
</p>

GHOST turns a goal into a schema-validated plan, authorizes each step against a deny-by-default
policy, and runs it under Landlock, seccomp or wasmtime. Every decision lands in a hash-chained log
before the tool starts. It calls a hosted model only if a workspace opts in. A policy check takes 90 ns.[^bench]

## Install

```sh
brew install ghost-tools/tap/ghost
cargo install ghost-cli ghost-sandbox
docker run --rm -it ghcr.io/ghost-tools/ghost:latest
```

Linux only: Landlock and seccomp are Linux features. `ghost-sandbox` provides the helper binaries
`ghost` runs next to itself. Nothing is published yet; the first tagged release publishes all of
these (#402), and until then you build from source (see the quickstart). Check an install with
`ghost --version`, which prints `ghost 0.4.2 (a7f3e1c)`. [Verify a release](docs/security.md#verifying-a-release)
before you run it.

## Demo

<p align="center">
  <img src="docs/assets/demo.gif" alt="Terminal recording: ghost init, ghost run, ghost trace, ghost audit verify" width="820">
</p>

`ghost run "create hello.txt with hello" --provider mock`

<a href="docs/demo.cast">asciinema recording</a> · <a href="docs/walkthrough.md">full walkthrough</a>

## Why

Most orchestration stacks trust the model's output. A plan that says to read `~/.ssh` runs with the
permissions of whatever process parsed it, and the privacy policy is a YAML file nobody enforces at
the router.

GHOST treats a plan as untrusted input. It's validated against a schema, authorized per step,
executed under kernel-enforced limits, and recorded before it runs. A step that reaches outside the
workspace meets Landlock, not a code review. The checks are cheap: an audit append takes 1.4 µs at
p50 and the whole planner adds 0.13 ms at p99.[^bench]

## Architecture

```mermaid
flowchart LR
  CLI[ghost CLI] --> Core
  subgraph Core[Rust core]
    direction TB
    P[planner] --> PO[policy] --> E[executor] --> S[sandbox]
    E --> A[(audit log)]
  end
  Core -- "gRPC over Unix socket" --> GW[Go gateway]
  GW --> R{router}
  R --> O[Ollama]
  R --> OA[OpenAI-compatible]
  Core -. OTLP .-> T[(traces)]
  GW -. OTLP .-> T
```

| Component | Language | Responsibility | Hot path? |
|---|---|---|---|
| `ghost-core`, `ghost-sandbox` | Rust | Planner, policy, executor, audit, bus; Landlock, seccomp and wasmtime | Yes |
| `ghost-ipc`, `ghost-cli` | Rust | gRPC over a 0600 Unix socket; the `ghost` binary | Yes, for IPC |
| `ghost-gateway`, `ghost-providers` | Go | HTTP and SSE edge, provider adapters, router (#231) | Yes, on the request path |
| `ghost-observability` | Rust | Redacted JSON logs, Prometheus metrics, OTLP | No |

Rust owns state and safety. Go owns bytes on the wire. The Go half is specified and tracked in
#231; everything else in this table runs today.

## Benchmarks

| Workload | p50 | p99 |
|---|---:|---:|
| Event bus, 50k events/s offered | 17.5 µs | 74.0 µs |
| Workspace read, 4 KiB | 65.6 µs | 117.9 µs |
| Workspace write, 4 KiB | 190.4 µs | 495.1 µs |
| Policy check, 3 rules | 90 ns | 142 ns |
| Provider fan-out (Ollama, local) | not measured, needs the router (#231) | |
| Planner, one validation retry vs valid first try | +8.7 µs | +24.6 µs |

[^bench]: Measured on a 2 vCPU Intel Xeon @ 2.30 GHz VM, 7 GB, Linux 6.18, rustc 1.97.0, release
    profile. Per-call timings, first 10% discarded, middle of 3 runs; frequency scaling and
    neighbors weren't controlled, so run-to-run spread is wide (event bus p50 10.8 to 18.0 µs).
    Methodology in [docs/benchmarks.md](docs/benchmarks.md). Run `just bench` to reproduce.

Full method, spread and the criterion component numbers are in [docs/benchmarks.md](docs/benchmarks.md).

## Comparison

| | Dispatch overhead | Language split | Sandbox model | Provider lock-in | Self-hostable |
|---|---|---|---|---|---|
| GHOST | 0.13 ms planner p99, mock provider | Rust data plane, Go gateway | Landlock, seccomp, wasmtime; per call | None; local first | Yes |
| Python orchestration library | Not published | Python | Usually none; tools run as the host process | Per-provider wrapper classes | Yes |
| Wasm-based sandbox runtime | Not published | Varies | Wasm only; no native tools | None, it doesn't route | Yes |
| Hosted agent platform | Not published | Not disclosed | Provider-managed | The platform's models | No |

The other three rows describe a category, not a product, and none of those categories publishes
a comparable dispatch figure, so we don't quote one. Corrections welcome via PR.

## Quickstart

```sh
cargo build --workspace
export PATH="$PWD/target/debug:$PATH" GHOST_HOME="$(mktemp -d)"
ghost init
ghost run "create hello.txt with hello" --provider mock
cat "$GHOST_HOME/workspace/hello.txt"
ghost trace run_
ghost audit verify
ghost doctor
```

`ghost doctor` runs the sandbox escape probes against your kernel. A debug build takes a few
minutes because it compiles wasmtime; later builds are incremental.

## Security model

- **Landlock** limits filesystem access and, on Linux 6.7 and later, TCP connections.
- **seccomp** allows a short list of syscalls; `fork`, `ptrace` and, unless a profile allows it, network sockets aren't on it.
- **wasmtime** instantiates tools with no imports: no filesystem, no network, bounded fuel, time and memory.
- **A SHA-256 hash chain** over the JSONL audit log makes edits, deletions and reordering detectable.

Reporting and scope: [SECURITY.md](SECURITY.md). Threat model and tests: [docs/security.md](docs/security.md).

## Documentation

| Concepts | Project |
|---|---|
| [Architecture](docs/architecture.md) | [Architecture decision records](docs/adr/0001-rust-data-plane-go-control-plane.md) |
| [Security](docs/security.md) | [RFCs](docs/rfc/0001-template.md) |
| [Providers](docs/providers.md) | [CHANGELOG](CHANGELOG.md) |
| [Tools](docs/tools.md) | [CONTRIBUTING](CONTRIBUTING.md) |
| [IPC](docs/ipc.md) | [CODE_OF_CONDUCT](CODE_OF_CONDUCT.md) |
| [Benchmarks](docs/benchmarks.md) | [Walkthrough](docs/walkthrough.md) |
| [Operations](docs/operations.md) | |
| [Runbooks](docs/runbooks/audit-chain-broken.md) | |

## Project layout

```text
.
├── crates
│   ├── ghost-cli
│   ├── ghost-core
│   ├── ghost-ipc
│   ├── ghost-observability
│   └── ghost-sandbox
├── deploy
│   ├── helm
│   ├── k8s
│   ├── nomad
│   ├── systemd
│   └── terraform
├── docs
│   ├── adr
│   ├── assets
│   ├── rfc
│   ├── runbooks
│   ├── architecture.md
│   ├── benchmarks.md
│   ├── demo.cast
│   ├── demo.tape
│   ├── ipc.md
│   ├── operations.md
│   ├── providers.md
│   ├── security.md
│   ├── tools.md
│   └── walkthrough.md
├── proto
│   ├── ghost
│   ├── buf.gen.yaml
│   └── buf.yaml
├── scripts
│   └── check-docs.py
├── Cargo.lock
├── Cargo.toml
├── CHANGELOG.md
├── clippy.toml
├── CODE_OF_CONDUCT.md
├── CONTRIBUTING.md
├── deny.toml
├── docker-compose.yaml
├── Dockerfile
├── justfile
├── rust-toolchain.toml
├── rustfmt.toml
└── SECURITY.md
```

## Community

Questions and ideas go to [Discussions](https://github.com/ghost-tools/ghost/discussions).
Vulnerabilities go to pruthvirajsabale2024.ainds@mmcoe.edu.in. Maintainers decide by consensus; changes to the
policy language, tool ABI, audit format or wire protocol need an accepted RFC first.

## License

GHOST is Apache-2.0. No third-party audit has been done; the escape and tamper tests that stand in
for one are listed in [docs/security.md](docs/security.md).

<p align="center">
  Made with ❤️ and a little bit of <b>Pruthvi's brain</b> 🧠
</p>
