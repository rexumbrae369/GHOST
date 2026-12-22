# ADR-0006: OTLP over vendor SDKs for telemetry

Status: accepted, 2026-12-19

## Context

Operators run GHOST next to whatever observability stack they already have: Tempo, Jaeger, Datadog,
Honeycomb, a cloud provider's tracing service. We don't want to ship N exporters, and we don't want
a vendor's client library, with its own dependency tree and update cadence, inside a process that
installs seccomp filters.

## Decision

Emit traces over OTLP/gRPC only, through the `tracing` ecosystem and `tracing-opentelemetry`.
Metrics are Prometheus text on `/metrics`, because that's what Kubernetes monitoring already scrapes.
Logs are structured JSON on stderr, written through a formatter that redacts sensitive keys before
anything reaches a sink.

OTLP export is behind the `otlp` cargo feature and the standard `OTEL_EXPORTER_OTLP_ENDPOINT`
variable, so a default build carries no OpenTelemetry dependencies and a deployment that doesn't set
the variable exports nothing.

Anyone who needs a vendor backend runs a collector, which every major vendor accepts OTLP into.

## Alternatives rejected

**A vendor SDK (Datadog, New Relic and similar).** Couples release cadence and security fixes to a
third party and puts their code in the data plane. Also makes the answer to "does this phone home?"
harder to give.

**OpenTracing or OpenCensus.** Both are archived.

**No tracing, logs only.** Cheaper, but a plan that crosses the gateway, the core and a provider
isn't debuggable from three separate log streams.

## Consequences

Exemplars linking metrics to trace ids aren't available yet because the `prometheus` crate has no
exemplar support; that's tracked in #377. Trace context across the Unix socket travels in gRPC
metadata.
