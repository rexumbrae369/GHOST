#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

//! Per-operation latency percentiles. Criterion reports means over batches, which hides the tail;
//! this harness times each call and sorts the samples, so p50 and p99 are real percentiles.
//! Run: `cargo bench -p ghost-core --bench latency`. Methodology: docs/benchmarks.md.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ghost_core::audit::{AuditEvent, AuditSink, MemoryAuditSink};
use ghost_core::bus::{EventBus, InProcBus};
use ghost_core::planner::{PlanRequest, Planner, SchemaPlanner};
use ghost_core::policy::{AuthRequest, PolicyEngine, RulePolicy};
use ghost_core::provider::MockProvider;
use ghost_core::tool::ToolRegistry;
use ghost_core::types::{Budget, Event, EventKind, Privacy, Risk};
use ghost_core::workspace::{JailedWorkspace, WorkspaceManager};
use serde_json::json;

const WARMUP_FRACTION: usize = 10; // discard the first 1/10 of samples

struct Row {
    name: &'static str,
    samples: usize,
    p50: Duration,
    p99: Duration,
    max: Duration,
}

fn summarize(name: &'static str, mut s: Vec<Duration>) -> Row {
    let skip = s.len() / WARMUP_FRACTION;
    s.drain(..skip);
    s.sort_unstable();
    let at = |q: f64| s[(((s.len() - 1) as f64) * q).round() as usize];
    Row { name, samples: s.len(), p50: at(0.50), p99: at(0.99), max: *s.last().unwrap() }
}

fn fmt(d: Duration) -> String {
    let ns = d.as_nanos();
    if ns < 10_000 {
        format!("{ns} ns")
    } else if ns < 10_000_000 {
        format!("{:.1} µs", ns as f64 / 1e3)
    } else {
        format!("{:.2} ms", ns as f64 / 1e6)
    }
}

fn event(seq: u64) -> Event {
    Event {
        run_id: "run_bench".into(),
        seq,
        ts_unix_ms: 0,
        kind: EventKind::StepFinished { step_id: "s1".into(), ok: true },
    }
}

/// Publish at a fixed offered rate and time each event from publish to receipt.
async fn bus_at_rate(rate_per_s: u64, total: u64) -> Vec<Duration> {
    let bus = Arc::new(InProcBus::new(8192));
    let mut sub = bus.subscribe();
    let sent: Arc<std::sync::Mutex<Vec<Instant>>> = Arc::new(std::sync::Mutex::new(Vec::with_capacity(total as usize)));
    let producer = {
        let bus = bus.clone();
        let sent = sent.clone();
        tokio::spawn(async move {
            let gap = Duration::from_nanos(1_000_000_000 / rate_per_s);
            let start = Instant::now();
            for i in 0..total {
                let due = start + gap * (i as u32);
                while Instant::now() < due {
                    tokio::task::yield_now().await;
                }
                sent.lock().unwrap().push(Instant::now());
                bus.publish(event(i)).await;
            }
        })
    };
    let mut lat = Vec::with_capacity(total as usize);
    while (lat.len() as u64) < total {
        let ev = sub.next().await.expect("bus closed");
        let t = sent.lock().unwrap()[ev.seq as usize];
        lat.push(t.elapsed());
    }
    producer.await.unwrap();
    lat
}

async fn time_n<F, Fut>(n: usize, mut f: F) -> Vec<Duration>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        f().await;
        out.push(t.elapsed());
    }
    out
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let mut rows = Vec::new();

    rows.push(summarize("event bus, 50k events/s offered", rt.block_on(bus_at_rate(50_000, 200_000))));

    let dir = tempfile::tempdir().unwrap();
    let ws = JailedWorkspace::new(dir.path()).unwrap();
    let payload = vec![b'x'; 4096];
    rt.block_on(ws.write("notes/a.txt", &payload)).unwrap();
    rows.push(summarize(
        "workspace read, 4 KiB",
        rt.block_on(time_n(50_000, || async {
            std::hint::black_box(ws.read("notes/a.txt").await.unwrap());
        })),
    ));
    rows.push(summarize(
        "workspace write, 4 KiB",
        rt.block_on(time_n(20_000, || async {
            ws.write("notes/b.txt", &payload).await.unwrap();
        })),
    ));

    let policy = RulePolicy::baseline();
    let args = json!({ "path": "a.txt" });
    rows.push(summarize(
        "policy check, 3 rules",
        rt.block_on(time_n(500_000, || async {
            std::hint::black_box(policy.authorize(&AuthRequest {
                tool: "workspace.write",
                risk: Risk::Low,
                privacy: Privacy::Public,
                args: &args,
            }));
        })),
    ));

    let sink = MemoryAuditSink::new();
    rows.push(summarize(
        "audit append, in memory",
        rt.block_on(time_n(100_000, || async {
            sink.append(AuditEvent::ToolCall {
                run_id: "r".into(),
                step_id: "s1".into(),
                tool: "calc".into(),
                args: json!({ "expr": "1+1" }),
            })
            .await
            .unwrap();
        })),
    ));

    let tools = Arc::new(ToolRegistry::with_builtin());
    let good = json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "workspace.write", "args": { "path": "a.txt", "contents": "x" } }] }).to_string();
    let req = PlanRequest {
        goal: "create a.txt with x".into(),
        budget: Budget::default(),
        seed: Some(1),
        privacy: Privacy::Public,
    };
    rows.push(summarize(
        "planner, valid first try",
        rt.block_on(time_n(50_000, || async {
            let p = SchemaPlanner::new(Arc::new(MockProvider::scripted([good.clone()])), tools.clone()).unwrap();
            std::hint::black_box(p.plan(&req).await.unwrap());
        })),
    ));
    rows.push(summarize(
        "planner, one validation retry",
        rt.block_on(time_n(50_000, || async {
            let p = SchemaPlanner::new(
                Arc::new(MockProvider::scripted(["not json".to_owned(), good.clone()])),
                tools.clone(),
            )
            .unwrap();
            std::hint::black_box(p.plan(&req).await.unwrap());
        })),
    ));

    println!("| workload | samples | p50 | p99 | max |");
    println!("|---|---:|---:|---:|---:|");
    for r in &rows {
        println!("| {} | {} | {} | {} | {} |", r.name, r.samples, fmt(r.p50), fmt(r.p99), fmt(r.max));
    }
}
