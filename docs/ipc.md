# IPC

The core and gateway use gRPC over a Unix-domain socket. `proto/ghost/v1/core.proto` defines health and streamed run events. Version skew is rejected before a request is accepted.

The Rust framing layer caps payloads at 1 MiB and rejects incomplete frames. The Go dialer uses `passthrough:///ghost-core` with a Unix socket dial function. TCP is not an IPC fallback.
