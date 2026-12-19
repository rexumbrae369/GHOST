# ADR 0010: gRPC over Unix sockets

Status: accepted, 2025-11-28.

The core and gateway communicate through gRPC over a Unix-domain socket. TCP is not a local fallback.

We rejected in-process FFI because the Rust and Go failure domains need independent restarts and upgrades. We rejected localhost TCP because it creates an avoidable listening surface and authentication question. Unix sockets use filesystem permissions and preserve a clear process boundary. The trade-off is platform-specific development support; production support is Linux.
