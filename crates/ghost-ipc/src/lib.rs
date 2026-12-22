//! gRPC over a Unix domain socket between the Rust data plane and the Go control plane.
//!
//! `RunServer` exposes the engine (run, approve). `GrpcProvider` is the other direction: the
//! core calls model providers that live in the Go `ghost-providers` service.

pub mod convert;
pub mod provider;
pub mod server;
pub mod transport;

/// Generated from `proto/ghost/v1/*.proto`.
#[allow(clippy::all, clippy::pedantic, missing_docs, missing_debug_implementations)]
pub mod pb {
    tonic::include_proto!("ghost.v1");
}

pub use provider::GrpcProvider;
pub use server::RunServer;
pub use transport::{connect_uds, serve_uds, ServeError};
