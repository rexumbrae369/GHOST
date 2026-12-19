# Development

The repository contains a Cargo workspace and a Go workspace. Rust 1.78 and Go 1.22.4 are the declared baseline versions.

## Local checks

```sh
cargo test --workspace
cargo fmt --check
go test -race ./services/ghost-gateway/... ./services/ghost-providers/... ./services/ghost-admin/... ./services/ghost-operator/...
docker compose config --quiet
kubectl kustomize deploy/k8s/overlays/dev
```

Run the Go commands from the repository root with workspace mode enabled. The Compose and Kustomize commands validate configuration rendering. They don't establish that the application runs successfully.

## Current scope

The CLI prints its version. The gateway exposes health and streamed mock responses. The complete CLI-to-core workflow and published release packages remain unverified. See [benchmarks](benchmarks.md) for the measurement plan.
