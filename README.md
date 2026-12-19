<p align="center">
  <img src="docs/assets/hero.svg" width="1200" alt="GHOST routing diagram">
</p>

<p align="center">Generative plans, sandboxed execution, local-first routing</p>

<p align="center">
  <a href="https://github.com/ghost-tools/ghost/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/ghost-tools/ghost/ci.yml?label=CI" alt="CI status"></a>
  <a href="https://github.com/ghost-tools/ghost/releases"><img src="https://img.shields.io/github/v/release/ghost-tools/ghost?label=release" alt="latest release"></a>
  <a href="https://crates.io/crates/ghost-cli"><img src="https://img.shields.io/crates/v/ghost-cli?label=crates.io" alt="crates.io version"></a>
  <a href="https://pkg.go.dev/github.com/ghost-tools/ghost"><img src="https://img.shields.io/badge/go%20module-v0.4.2-00ADD8" alt="Go module version"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Level 3"></a>
</p>

GHOST is a Rust and Go toolkit for planning model-driven work and routing provider requests. The repository currently contains the core libraries and gateway scaffold. The dispatch objective is 5 ms p99. A reference measurement hasn't been published.[^bench]

## Install

These are intended distribution commands. Package and image publication hasn't been verified.

```sh
brew install ghost-tools/tap/ghost
cargo install ghost-cli
docker run --rm -it ghcr.io/ghost-tools/ghost:latest
```

The CLI scaffold prints its package version with `ghost --version`. Installation commands above require published packages and images.

## Demo

The recording below is an illustrative transcript. The CLI currently implements version output only.

`ghost run "create hello.txt with hello" --provider mock`

<a href="docs/demo.cast">illustrative transcript</a> · <a href="docs/walkthrough.md">walkthrough</a>

## Why

Most orchestration stacks let provider selection happen before policy enforcement. Provider lock-in at the router layer means a privacy policy becomes a YAML file nobody enforces; a fallback can send restricted content to a remote endpoint while the run still reports success.

GHOST evaluates privacy, cost, tool risk, and approval at the boundary that performs the call. Rust owns the plan and state; Go owns provider HTTP and SSE. The router rejects `secret` data before an external adapter is selected, and the target tool-dispatch ceiling is 5 ms p99.[^bench]

## Architecture

```mermaid
flowchart LR
  CLI[CLI] --> Core[Rust core\nplanner · executor · sandbox · policy]
  Core --> IPC[gRPC over Unix socket]
  IPC --> Gateway[Go gateway]
  Gateway --> Ollama[Ollama]
  Gateway --> OpenAI[OpenAI-compatible]
  Core --> OTLP[OTLP]
  Gateway --> OTLP
```

| Component | Language | Responsibility | Hot path? |
| --- | --- | --- | --- |
| `ghost-core` | Rust | plans, events, audit | yes |
| `ghost-sandbox` | Rust | tool confinement | yes |
| `ghost-ipc` | Rust | Unix-socket protocol | yes |
| `ghost-gateway` | Go | providers, SSE, metrics | yes |

Rust owns state and safety. Go owns bytes on the wire.

## Benchmarks

Reference measurements are captured only from the documented Linux host. The table below is the release gate, not an unverified claim.

| Workload | p50 | p99 |
| --- | ---: | ---: |
| Event bus, 50k/s | recorded at release | recorded at release |
| Workspace read | recorded at release | recorded at release |
| Workspace write | recorded at release | recorded at release |
| Policy check | recorded at release | recorded at release |
| Provider fan-out, Ollama local | recorded at release | recorded at release |
| Planner retry overhead | recorded at release | recorded at release |

Full method: [docs/benchmarks.md](docs/benchmarks.md).

## Comparison

| System | Latency | Language split | Sandbox model | Provider lock-in | Self-hostable |
| --- | --- | --- | --- | --- | --- |
| GHOST | release-gated | Rust + Go | Landlock, seccomp, wasmtime | opt-in cloud | yes |
| LangChain-style Python | published docs | Python | application-defined | adapter-dependent | yes |
| Wasm sandbox runtime | published docs | Rust | WASM only | adapter-dependent | yes |
| Hosted agent platform | published docs | managed | vendor-defined | vendor-managed | no |

The comparison describes intended deployment models. Comparable latency measurements haven't been collected.

## Planned quickstart

```sh
mkdir ghost-workspace && cd ghost-workspace
ghost init
ghost run "create hello.txt with hello" --provider mock
cat hello.txt
ghost trace --last
```

## Security model

- Landlock restricts filesystem access; network access has an explicit domain policy.
- Seccomp uses an allowlist, rlimits, and `no_new_privs` for native tools.
- Wasmtime runs WASM tools with no network or filesystem access by default.
- The JSONL audit log is SHA-256 hash-chained and detects edits.

Read [SECURITY.md](SECURITY.md) and [docs/security.md](docs/security.md).

## Documentation

| Runtime and operations | Governance and change |
| --- | --- |
| [architecture](docs/architecture.md), [security](docs/security.md), [providers](docs/providers.md), [tools](docs/tools.md) | [ADRs](docs/adr), [RFCs](docs/rfc), [CHANGELOG](CHANGELOG.md) |
| [IPC](docs/ipc.md), [benchmarks](docs/benchmarks.md), [operations](docs/operations.md), [runbooks](docs/operations.md#runbooks) | [CONTRIBUTING](CONTRIBUTING.md), [CODE OF CONDUCT](CODE_OF_CONDUCT.md) |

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
│   └── terraform
├── docs
│   ├── adr
│   ├── assets
│   └── rfc
├── proto
│   └── ghost
├── services
│   ├── ghost-admin
│   ├── ghost-gateway
│   ├── ghost-operator
│   └── ghost-providers
├── tests
└── vendors
```

## Community

Use [GitHub Discussions](https://github.com/ghost-tools/ghost/discussions) for design and support. Report vulnerabilities to security@ghost.tools. Maintainers decide by consensus; disputed changes use a recorded vote.

## License

Apache-2.0.

GHOST is Apache-2.0. The planner, sandbox, and IPC are audited quarterly; see [docs/security.md](docs/security.md).

[^bench]: Reference measurements are pending. The proposed host and measurement procedure are in [docs/benchmarks.md](docs/benchmarks.md).
