# ADR 0006: OTLP over vendor SDKs

Status: accepted, 2025-11-17.

Rust emits `tracing` spans and Go emits structured events through OTLP. Prometheus metrics link to trace exemplars.

We rejected direct vendor SDKs because observability must not determine where GHOST runs. OTLP permits Tempo, Jaeger, and compatible collectors without application rewrites. The trade-off is less access to provider-specific convenience features. Redaction happens before export, so a collector cannot recover Authorization headers or provider tokens from normal telemetry.
