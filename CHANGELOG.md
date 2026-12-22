# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.2] - 2026-12-22

The Rust data plane: `ghost-core`, `ghost-sandbox`, `ghost-ipc`, `ghost-observability` and the
`ghost` CLI. The Go control plane isn't part of this release (#231).

### Added

- Planner with JSON Schema validation, one validation retry, seeded determinism and token,
  wall-clock and tool-call budgets.
- Deny-by-default policy engine; high-risk tools can't be auto-allowed.
- Hash-chained JSONL audit log with `ghost audit verify` and a fail-closed open.
- Native sandbox (`no_new_privs`, rlimits, Landlock, seccomp) and a wasmtime host with an empty
  linker, fuel, epoch deadline and store limits.
- gRPC over a 0600 Unix socket with a same-uid peer check.
- Tools: `workspace.read`, `workspace.write`, `workspace.list`, `calc`, `wasm.run`, and `shell`
  (disabled by default, approval required).
- `ghost doctor`, which runs the escape probes against the host kernel.
- Prometheus metrics, redacting JSON logs and optional OTLP export.
- Fuzz targets for the planner JSON parser, policy parser, calc, audit file, workspace paths and
  the sandbox profile.
- `ghost serve` runs the sandbox escape probes once at startup and counts failures in
  `ghost_sandbox_escapes_total{kind}` (#395).
- Kubernetes manifests (Helm chart, kustomize overlays), a Terraform module, systemd units, a Nomad job and
  a Docker Compose file under `deploy/`.
- Release pipeline: signed, multi-arch archives and images with SLSA level 3 provenance and an SBOM,
  `.deb` and `.rpm` packages, a Homebrew formula, and crates.io publishing (#402).
- `LICENSE` (Apache-2.0), which the manifests already declared.
- Per-operation latency harness: `cargo bench -p ghost-core --bench latency` reports p50 and p99.

### Changed

- `ghost serve` shuts down on SIGTERM as well as SIGINT, so `systemctl stop`, `docker stop` and
  Kubernetes pod termination stop it cleanly (#394).

### Fixed

- `ghost trace | head` and other closed-pipe cases exit quietly instead of panicking with `Broken pipe` (#396).
- `ghost-ipc` now builds from crates.io. Its `build.rs` read `../../proto`, which isn't in a published
  crate; the crate carries a copy and CI fails if the two differ (#397).

### Security

- A sandbox profile that asks for a TCP port allowlist on a kernel without Landlock ABI 4 now fails
  instead of running without the network rule.

[Unreleased]: https://github.com/ghost-tools/ghost/compare/v0.4.2...HEAD
[0.4.2]: https://github.com/ghost-tools/ghost/releases/tag/v0.4.2
