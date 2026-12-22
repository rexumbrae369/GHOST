//! OTLP/gRPC span export, bridged from `tracing` spans.

use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{SpanExporter, WithExportConfig};
use opentelemetry_sdk::trace::SdkTracerProvider;
use opentelemetry_sdk::Resource;
use tracing::Subscriber;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::Layer;

type BoxedLayer<S> = Box<dyn Layer<S> + Send + Sync + 'static>;

pub fn layer<S>(endpoint: &str, service_name: &str) -> Result<(BoxedLayer<S>, SdkTracerProvider), String>
where
    S: Subscriber + for<'a> LookupSpan<'a> + Send + Sync,
{
    let exporter = SpanExporter::builder().with_tonic().with_endpoint(endpoint).build().map_err(|e| e.to_string())?;
    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(Resource::builder().with_service_name(service_name.to_owned()).build())
        .build();
    let tracer = provider.tracer("ghost");
    Ok((Box::new(tracing_opentelemetry::layer().with_tracer(tracer)), provider))
}
