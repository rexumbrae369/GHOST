use criterion::{criterion_group, criterion_main, Criterion};
use ghost_core::{AuditLog, Policy, PolicyEngine, Risk};
fn policy(c: &mut Criterion) { c.bench_function("policy_allow", |b| b.iter(|| Policy::default().authorize("bench", "calc", Risk::Low, false))); }
fn audit(c: &mut Criterion) { c.bench_function("audit_append", |b| b.iter(|| { let mut log = AuditLog::default(); log.append(1, "bench", serde_json::json!({"n":1})); })); }
criterion_group!(benches, policy, audit); criterion_main!(benches);
