use criterion::{criterion_group, criterion_main, Criterion}; use ghost_ipc::{encode, Envelope, PROTOCOL_VERSION};
fn frame(c: &mut Criterion) { let event = Envelope { version: PROTOCOL_VERSION, request_id: "bench".into(), kind: "event".into(), payload: serde_json::json!({"x":1}) }; c.bench_function("ipc_encode", |b| b.iter(|| encode(&event))); }
criterion_group!(benches, frame); criterion_main!(benches);
