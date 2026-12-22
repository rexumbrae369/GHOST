//! GHOST observability.
//!
//! - [`logging`]: structured JSON logs. Every field goes through a redaction pass first.
//! - [`metrics`]: Prometheus counters and histograms fed from the core event bus.
//! - [`otlp`]: OTLP trace export (feature `otlp`).

pub mod logging;
pub mod metrics;
#[cfg(feature = "otlp")]
pub mod otlp;
pub mod scrub;

pub use logging::{init, subscriber_with_writer, Config, Guard, InitError, RedactingJson};
pub use metrics::{serve_metrics, spawn_recorder, Metrics};
