#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

//! Core hot-path benchmarks. Methodology and the pinned-CPU runner live in docs/benchmarks.md.

use std::sync::Arc;

use criterion::{black_box, criterion_group, criterion_main, BatchSize, Criterion, Throughput};
use ghost_core::audit::{AuditEvent, AuditSink, MemoryAuditSink};
use ghost_core::bus::{EventBus, InProcBus};
use ghost_core::planner::{PlanRequest, Planner, SchemaPlanner};
use ghost_core::policy::{AuthRequest, PolicyEngine, RulePolicy};
use ghost_core::provider::MockProvider;
use ghost_core::tool::ToolRegistry;
use ghost_core::types::{Budget, Event, EventKind, Privacy, Risk};
use ghost_core::workspace::{JailedWorkspace, WorkspaceManager};
use serde_json::json;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

fn event(seq: u64) -> Event {
    Event {
        run_id: "run_bench".into(),
        seq,
        ts_unix_ms: 0,
        kind: EventKind::StepFinished { step_id: "s1".into(), ok: true },
    }
}

fn bench_bus(c: &mut Criterion) {
    let rt = rt();
    let mut g = c.benchmark_group("event_bus");
    g.throughput(Throughput::Elements(1));
    let bus = InProcBus::new(4096);
    g.bench_function("publish+receive", |b| {
        b.iter_custom(|iters| {
            rt.block_on(async {
                let mut sub = bus.subscribe();
                let start = std::time::Instant::now();
                for i in 0..iters {
                    bus.publish(event(i)).await;
                    black_box(sub.next().await);
                }
                start.elapsed()
            })
        });
    });
    g.finish();
}

fn bench_workspace(c: &mut Criterion) {
    let rt = rt();
    let dir = tempfile::tempdir().unwrap();
    let ws = JailedWorkspace::new(dir.path()).unwrap();
    let payload = vec![b'x'; 4096];
    rt.block_on(ws.write("notes/a.txt", &payload)).unwrap();

    let mut g = c.benchmark_group("workspace");
    g.bench_function("read 4 KiB", |b| {
        b.to_async(&rt).iter(|| async { black_box(ws.read("notes/a.txt").await.unwrap()) });
    });
    g.bench_function("write 4 KiB (no fsync)", |b| {
        b.to_async(&rt).iter(|| async { ws.write("notes/b.txt", &payload).await.unwrap() });
    });
    g.finish();
}

fn bench_policy(c: &mut Criterion) {
    let policy = RulePolicy::baseline();
    let args = json!({ "path": "a.txt" });
    let mut g = c.benchmark_group("policy");
    g.bench_function("authorize allow (baseline, 3 rules)", |b| {
        b.iter(|| {
            black_box(policy.authorize(&AuthRequest {
                tool: "workspace.write",
                risk: Risk::Low,
                privacy: Privacy::Public,
                args: &args,
            }))
        });
    });
    g.bench_function("authorize default-deny", |b| {
        b.iter(|| {
            black_box(policy.authorize(&AuthRequest {
                tool: "shell",
                risk: Risk::High,
                privacy: Privacy::Public,
                args: &args,
            }))
        });
    });
    g.finish();
}

fn bench_planner(c: &mut Criterion) {
    let rt = rt();
    let tools = Arc::new(ToolRegistry::with_builtin());
    let good = json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "workspace.write", "args": { "path": "a.txt", "contents": "x" } }] }).to_string();
    let req = PlanRequest {
        goal: "create a.txt with x".into(),
        budget: Budget::default(),
        seed: Some(1),
        privacy: Privacy::Public,
    };

    let mut g = c.benchmark_group("planner");
    g.bench_function("valid on first attempt", |b| {
        b.to_async(&rt).iter_batched(
            || {
                (
                    SchemaPlanner::new(Arc::new(MockProvider::scripted([good.clone()])), tools.clone()).unwrap(),
                    req.clone(),
                )
            },
            |(p, r)| async move { black_box(p.plan(&r).await.unwrap()) },
            BatchSize::SmallInput,
        );
    });
    g.bench_function("one retry then valid", |b| {
        b.to_async(&rt).iter_batched(
            || {
                (
                    SchemaPlanner::new(
                        Arc::new(MockProvider::scripted(["not json".to_owned(), good.clone()])),
                        tools.clone(),
                    )
                    .unwrap(),
                    req.clone(),
                )
            },
            |(p, r)| async move { black_box(p.plan(&r).await.unwrap()) },
            BatchSize::SmallInput,
        );
    });
    g.finish();
}

fn bench_audit(c: &mut Criterion) {
    let rt = rt();
    let sink = MemoryAuditSink::new();
    let mut g = c.benchmark_group("audit");
    g.bench_function("append (SHA-256 chain, in memory)", |b| {
        b.to_async(&rt).iter(|| async {
            black_box(
                sink.append(AuditEvent::ToolCall {
                    run_id: "r".into(),
                    step_id: "s1".into(),
                    tool: "calc".into(),
                    args: json!({ "expr": "1+1" }),
                })
                .await
                .unwrap(),
            )
        });
    });
    g.finish();
}

criterion_group!(benches, bench_bus, bench_workspace, bench_policy, bench_planner, bench_audit);
criterion_main!(benches);
