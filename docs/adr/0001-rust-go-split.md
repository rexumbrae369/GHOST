# ADR 0001: Rust data plane, Go control plane

Status: accepted, 2025-11-04.

Rust owns planning, execution state, policy, sandbox setup, event ordering, and audit. Go owns HTTP, provider adapters, SSE, metrics, and Kubernetes integration. The boundary is gRPC over a Unix socket.

We rejected a Go-only product because native sandbox and memory-safe state machinery are central to the risk model. We rejected Rust-only because provider APIs and control-plane integrations change frequently and the Go ecosystem is the operational fit. The split has a maintenance cost: protocol changes require two implementations. Versioned protobuf contracts and generated clients make that cost explicit.
