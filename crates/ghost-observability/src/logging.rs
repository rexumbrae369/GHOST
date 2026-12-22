//! JSON log lines on stderr: `{"ts_unix_ms":..,"level":..,"target":..,"message":..,"spans":[..],<fields>}`.
//!
//! Redaction happens in the formatter, after fields are collected and before anything is written,
//! so a `tracing::info!(authorization = %hdr, ...)` can't leak no matter which layer sees it.

use std::fmt;

use ghost_core::redact::{is_sensitive_key, REDACTED};
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::scrub::scrub_str;

#[derive(Default)]
struct JsonVisitor {
    fields: Map<String, Value>,
}

impl JsonVisitor {
    fn put(&mut self, field: &Field, v: Value) {
        let key = field.name().to_owned();
        let v = if is_sensitive_key(&key) {
            Value::String(REDACTED.into())
        } else {
            match v {
                Value::String(s) => Value::String(scrub_str(&s)),
                other => other,
            }
        };
        self.fields.insert(key, v);
    }
}

impl Visit for JsonVisitor {
    fn record_str(&mut self, f: &Field, v: &str) {
        self.put(f, Value::String(v.to_owned()));
    }
    fn record_i64(&mut self, f: &Field, v: i64) {
        self.put(f, v.into());
    }
    fn record_u64(&mut self, f: &Field, v: u64) {
        self.put(f, v.into());
    }
    fn record_bool(&mut self, f: &Field, v: bool) {
        self.put(f, v.into());
    }
    fn record_f64(&mut self, f: &Field, v: f64) {
        self.put(f, serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number));
    }
    fn record_debug(&mut self, f: &Field, v: &dyn fmt::Debug) {
        self.put(f, Value::String(format!("{v:?}")));
    }
}

/// Formats events as one JSON object per line, with redaction.
#[derive(Debug, Clone, Copy, Default)]
pub struct RedactingJson;

impl<S, N> FormatEvent<S, N> for RedactingJson
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(&self, ctx: &FmtContext<'_, S, N>, mut writer: Writer<'_>, event: &Event<'_>) -> fmt::Result {
        let mut v = JsonVisitor::default();
        event.record(&mut v);
        let mut obj = Map::new();
        obj.insert("ts_unix_ms".into(), ghost_core::types::now_unix_ms().into());
        obj.insert("level".into(), event.metadata().level().as_str().to_ascii_lowercase().into());
        obj.insert("target".into(), event.metadata().target().into());
        if let Some(scope) = ctx.event_scope() {
            let spans: Vec<Value> = scope.from_root().map(|s| Value::String(s.name().to_owned())).collect();
            if !spans.is_empty() {
                obj.insert("spans".into(), Value::Array(spans));
            }
        }
        if let Some(msg) = v.fields.remove("message") {
            obj.insert("message".into(), msg);
        }
        for (k, val) in v.fields {
            // Fields can't overwrite the envelope.
            obj.entry(k).or_insert(val);
        }
        let line = serde_json::to_string(&Value::Object(obj)).map_err(|_| fmt::Error)?;
        writeln!(writer, "{line}")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("a global subscriber is already set")]
    AlreadySet,
    #[error("bad log filter: {0}")]
    Filter(String),
    #[error("otlp: {0}")]
    Otlp(String),
}

#[derive(Debug, Clone)]
pub struct Config {
    /// `EnvFilter` syntax. `RUST_LOG` wins when set.
    pub filter: String,
    /// OTLP gRPC endpoint. Ignored unless built with the `otlp` feature.
    pub otlp_endpoint: Option<String>,
    pub service_name: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { filter: "info".into(), otlp_endpoint: None, service_name: "ghost-core".into() }
    }
}

/// Keeps the trace exporter alive. Drop it (or call [`Guard::shutdown`]) to flush spans.
#[must_use]
pub struct Guard {
    #[cfg(feature = "otlp")]
    provider: Option<opentelemetry_sdk::trace::SdkTracerProvider>,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guard").finish_non_exhaustive()
    }
}

impl Guard {
    pub fn shutdown(self) {
        #[cfg(feature = "otlp")]
        if let Some(p) = &self.provider {
            let _ = p.shutdown();
        }
    }
}

fn filter(cfg: &Config) -> Result<EnvFilter, InitError> {
    match std::env::var("RUST_LOG") {
        Ok(v) if !v.is_empty() => EnvFilter::try_new(v),
        _ => EnvFilter::try_new(&cfg.filter),
    }
    .map_err(|e| InitError::Filter(e.to_string()))
}

/// Installs the global subscriber: JSON logs on stderr, plus OTLP spans when configured.
pub fn init(cfg: &Config) -> Result<Guard, InitError> {
    let fmt_layer = tracing_subscriber::fmt::layer().event_format(RedactingJson).with_writer(std::io::stderr);
    #[cfg(feature = "otlp")]
    let (otel, provider) = match &cfg.otlp_endpoint {
        Some(ep) => {
            let (l, p) = crate::otlp::layer(ep, &cfg.service_name).map_err(InitError::Otlp)?;
            (Some(l), Some(p))
        }
        None => (None, None),
    };
    let registry = tracing_subscriber::registry();
    #[cfg(feature = "otlp")]
    let registry = registry.with(otel);
    registry.with(filter(cfg)?).with(fmt_layer).try_init().map_err(|_| InitError::AlreadySet)?;
    Ok(Guard {
        #[cfg(feature = "otlp")]
        provider,
    })
}

/// A subscriber that writes redacted JSON to `make_writer`. Used by tests and by embedders.
pub fn subscriber_with_writer<W>(make_writer: W, filter: &str) -> impl Subscriber + Send + Sync
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::registry()
        .with(EnvFilter::new(filter))
        .with(tracing_subscriber::fmt::layer().event_format(RedactingJson).with_writer(make_writer))
}
