use criterion::{criterion_group, criterion_main, Criterion};
use ghost_sandbox::{validate_native, NativeSandboxPolicy};
fn validate(c: &mut Criterion) { c.bench_function("native_policy_validate", |b| b.iter(|| validate_native(&NativeSandboxPolicy::default()))); }
criterion_group!(benches, validate); criterion_main!(benches);
